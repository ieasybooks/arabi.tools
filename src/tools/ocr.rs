//! PDF and image OCR through Google Drive (Tahweel) and local Waraqa v1 CPU models.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context, bail, ensure};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, ImageFormat, ImageReader, Limits, Luma};
use pdfium_render::prelude::{PdfDocument, PdfRenderConfig, Pdfium, PdfiumError};
use tahweel::{DocumentStatus, Event, Format, Input, OutputWriter, Tahweel};
use tahweel_drive::{DriveAuth, DriveConfig, DriveRecognizer, ServiceAccountKey};
use tempfile::TempDir;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use waraqa::{InferenceOptions, LineCrop, Model as WaraqaModel, Waraqa, models as waraqa_models};

use crate::queue::{JobId, Progress, Queue, Rejection, Slots, Upload};
use crate::tools::pool::EnginePool;

pub use super::{KEEP_FINISHED, MAX_UPLOAD_BYTES};
pub const EXTENSIONS: [&str; 4] = ["pdf", "jpg", "jpeg", "png"];

const MAX_DRIVE_PAGES: usize = 1_000;
const MAX_WARAQA_PAGES: usize = 25;
/// Maximum concurrent local Waraqa engines so CPU and memory remain bounded under load.
const MAX_WARAQA_ENGINES: usize = 1;
/// PDF rasterization DPI matching Waraqa's training and reference pipeline.
const WARAQA_PDF_DPI: f64 = 200.0;
/// Maximum rendered PDF page or decoded image side in pixels passed to Waraqa.
const WARAQA_MAX_SIDE: u32 = 2_200;
/// Explicit upload image dimension and pixel bounds enforced before decoding pixels.
const MAX_IMAGE_SIDE: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const MAX_IMAGE_DECODE_BYTES: u64 = 256 * 1024 * 1024;

type WaraqaPool = EnginePool<(), Waraqa>;

/// Selectable OCR backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Engine {
    #[default]
    Drive,
    Waraqa,
}

impl Engine {
    pub const ALL: [Self; 2] = [Self::Drive, Self::Waraqa];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::Waraqa => "waraqa",
        }
    }

    pub const fn max_pages(self) -> usize {
        match self {
            Self::Drive => MAX_DRIVE_PAGES,
            Self::Waraqa => MAX_WARAQA_PAGES,
        }
    }
}

impl FromStr for Engine {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "drive" => Ok(Self::Drive),
            "waraqa" => Ok(Self::Waraqa),
            _ => Err(()),
        }
    }
}

/// Clones share the Drive recognizer, Waraqa model pool and job queue.
#[derive(Clone)]
pub struct Ocr {
    pub queue: Queue<Document>,
    recognizer: Arc<OnceLock<DriveRecognizer>>,
    waraqa: Arc<OnceLock<Arc<WaraqaPool>>>,
    waraqa_init: Arc<Semaphore>,
    pdfium_library: Option<PathBuf>,
    /// Preflight runs before queueing; keep many simultaneous uploads from decoding at once.
    validation: Arc<Semaphore>,
}

/// A finished document, with each download rendered once and retained with the preview.
pub struct Document {
    pub name: String,
    pub engine: Engine,
    pub pages: Vec<String>,
    pub text: Vec<u8>,
    pub docx: Vec<u8>,
    pub json: Vec<u8>,
}

/// Owns the upload directory until validation, queueing and processing have all finished.
pub struct UploadedDocument {
    directory: TempDir,
    pub path: PathBuf,
}

impl UploadedDocument {
    pub fn new(file_name: &str) -> Result<Self, DocumentProblem> {
        let extension = extension(file_name).ok_or(DocumentProblem::WrongType)?;
        let directory = tempfile::Builder::new()
            .prefix("ocr-upload-")
            .tempdir()
            .map_err(|_| DocumentProblem::Unreadable)?;
        let path = directory.path().join(format!("document.{extension}"));
        Ok(Self { directory, path })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentProblem {
    Missing,
    WrongType,
    TooLarge,
    TooManyPages(usize),
    Unreadable,
}

/// Parses the environment's JSON array without including its contents in errors.
pub fn drive_config(json: &str) -> anyhow::Result<DriveConfig> {
    let values: Vec<serde_json::Value> = serde_json::from_str(json)
        .map_err(|_| anyhow::anyhow!("DRIVE_SERVICE_ACCOUNTS must be a JSON array"))?;
    ensure!(!values.is_empty(), "DRIVE_SERVICE_ACCOUNTS is empty");
    let keys = values
        .iter()
        .map(|value| ServiceAccountKey::from_json(&value.to_string()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| anyhow::anyhow!("DRIVE_SERVICE_ACCOUNTS contains an invalid key"))?;
    let mut config = DriveConfig::new(DriveAuth::ServiceAccounts(keys));
    config.language = None;
    Ok(config)
}

impl Ocr {
    /// OCR without engines yet; [`initialize`](Self::initialize) starts Google Drive and
    /// [`initialize_waraqa`](Self::initialize_waraqa) loads local Waraqa v1. Jobs run in the
    /// shared `slots`.
    pub fn unavailable(slots: &Slots) -> Self {
        Self {
            queue: Queue::new(super::limits(), slots)
                .with_tool("ocr")
                .with_engine_limit(Engine::Waraqa.as_str(), MAX_WARAQA_ENGINES),
            recognizer: Arc::default(),
            waraqa: Arc::default(),
            waraqa_init: Arc::new(Semaphore::new(1)),
            pdfium_library: None,
            validation: Arc::new(Semaphore::new(1)),
        }
    }

    #[must_use]
    pub fn with_pdfium_library(mut self, path: Option<PathBuf>) -> Self {
        self.pdfium_library = path;
        self
    }

    pub async fn new(
        config: DriveConfig,
        pdfium_library: Option<PathBuf>,
        slots: &Slots,
    ) -> anyhow::Result<Self> {
        let ocr = Self::unavailable(slots).with_pdfium_library(pdfium_library);
        ocr.initialize(config).await?;
        Ok(ocr)
    }

    /// Starts the shared Drive recognizer once. Serve the site while awaiting this: a slow Drive
    /// startup must not delay transcription. All clones become available after the probe.
    pub async fn initialize(&self, config: DriveConfig) -> anyhow::Result<()> {
        let recognizer = DriveRecognizer::new(config)
            .await
            .context("starting Drive OCR")?;
        // Token validation alone does not detect accounts without Drive storage. A blank
        // page exercises conversion, export and deletion before accepting any uploads.
        let mut image = std::io::Cursor::new(Vec::new());
        GrayImage::from_pixel(128, 128, Luma([255]))
            .write_to(&mut image, image::ImageFormat::Png)?;
        recognizer
            .recognize_page(&tahweel::PageImage::new(
                image.into_inner(),
                tahweel::ImageFormat::Png,
                128,
                128,
            ))
            .await
            .context("checking Drive OCR storage")?;
        self.recognizer
            .set(recognizer)
            .map_err(|_| anyhow::anyhow!("Drive OCR was already initialized"))
    }

    /// Verifies pinned artifacts in `cache_dir/waraqa/v1` and probes a local CPU engine.
    /// No request or startup path downloads models. Serve the site while awaiting this.
    pub async fn initialize_waraqa(
        &self,
        cache_dir: &Path,
        runtime_path: Option<PathBuf>,
    ) -> anyhow::Result<()> {
        let permit = self.waraqa_init.clone().acquire_owned().await?;
        let waraqa = Arc::clone(&self.waraqa);
        let cache_dir = cache_dir.to_owned();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            ensure!(waraqa.get().is_none(), "Waraqa OCR was already initialized");
            let pool = load_waraqa_pool(
                &cache_dir,
                runtime_path.as_deref(),
                MAX_WARAQA_ENGINES.min(super::limits().running),
            )?;
            waraqa
                .set(Arc::new(pool))
                .map_err(|_| anyhow::anyhow!("Waraqa OCR was already initialized"))
        })
        .await?
    }

    pub fn engine_available(&self, engine: Engine) -> bool {
        match engine {
            Engine::Drive => self.recognizer.get().is_some(),
            Engine::Waraqa => self.waraqa.get().is_some(),
        }
    }

    pub fn is_available(&self) -> bool {
        Engine::ALL
            .into_iter()
            .any(|engine| self.engine_available(engine))
    }

    /// Default engine for visitors: first available engine in [`Engine::ALL`].
    pub fn default_engine(&self) -> Option<Engine> {
        Engine::ALL
            .into_iter()
            .find(|&engine| self.engine_available(engine))
    }

    /// The engine chosen for `id`, once its upload has been accepted.
    pub fn job_engine(&self, id: &JobId) -> Option<Engine> {
        self.queue.job_engine(id)?.parse().ok()
    }

    /// Checks the actual document against `engine`'s limits before it joins the queue. The
    /// blocking task owns the directory, so disconnecting during validation cannot leave an
    /// upload behind.
    pub async fn validate(
        &self,
        upload: UploadedDocument,
        engine: Engine,
    ) -> Result<UploadedDocument, DocumentProblem> {
        let library = self.pdfium_library.clone();
        let max_pages = engine.max_pages();
        let permit = self
            .validation
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| DocumentProblem::Unreadable)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            check_document(&upload.path, library.as_deref(), max_pages)?;
            Ok(upload)
        })
        .await
        .map_err(|_| DocumentProblem::Unreadable)?
    }

    pub fn submit(
        &self,
        reservation: Upload<Document>,
        upload: UploadedDocument,
        name: String,
        engine: Engine,
    ) -> Result<(), Rejection> {
        match engine {
            Engine::Drive => self.submit_drive(reservation, upload, name),
            Engine::Waraqa => self.submit_waraqa(reservation, upload, name),
        }
    }

    fn submit_drive(
        &self,
        reservation: Upload<Document>,
        upload: UploadedDocument,
        name: String,
    ) -> Result<(), Rejection> {
        let Some(recognizer) = self.recognizer.get().cloned() else {
            return Err(Rejection::Closed);
        };
        let library = self.pdfium_library.clone();
        let max_pages = Engine::Drive.max_pages();
        reservation
            .with_engine(Engine::Drive.as_str())
            .submit_cancellable(move |progress, cancellation| async move {
                let mut builder = Tahweel::builder(recognizer)
                    .output(OutputWriter::new().formats([]))
                    .cancellation_token(cancellation.clone());
                if let Some(library) = library {
                    builder = builder.pdfium_library(library);
                }
                let pipeline = builder.build();
                let tracker = Mutex::new(PageProgress::default());
                let report = |event| {
                    let mut tracker = tracker.lock().unwrap_or_else(PoisonError::into_inner);
                    if tracker.update(&event) {
                        if tracker.total > max_pages {
                            cancellation.cancel();
                        }
                        progress.pages(tracker.done, tracker.total);
                    }
                };
                // Keep awaiting after cancellation: active pages must export and delete their
                // Drive documents before the directory and the running slot are released.
                let result = pipeline
                    .run([Input::from(upload.path.clone())], &report)
                    .await;
                drop(upload.directory);
                let result = result?;
                ensure!(
                    !result.cancelled && result.failures() == 0,
                    "OCR did not finish"
                );
                let mut documents = result.documents.into_iter();
                let document = documents.next().context("OCR returned no document")?;
                ensure!(documents.next().is_none(), "expected exactly one document");
                let DocumentStatus::Converted { pages, .. } = document.status else {
                    bail!("OCR did not return pages");
                };
                ensure!(pages.len() <= max_pages, "OCR exceeded the page limit");
                tokio::task::spawn_blocking(move || render(name, Engine::Drive, pages)).await?
            })
    }

    fn submit_waraqa(
        &self,
        reservation: Upload<Document>,
        upload: UploadedDocument,
        name: String,
    ) -> Result<(), Rejection> {
        let Some(pool) = self.waraqa.get().cloned() else {
            return Err(Rejection::Closed);
        };
        let library = self.pdfium_library.clone();
        reservation
            .with_engine(Engine::Waraqa.as_str())
            .submit_cancellable(move |progress, cancellation| async move {
                pool.run_cancellable(
                    (),
                    cancellation.clone(),
                    || anyhow::anyhow!("OCR cancelled"),
                    move |engine| {
                        let pages = recognize_waraqa(
                            engine,
                            &upload.path,
                            library.as_deref(),
                            &progress,
                            &cancellation,
                        );
                        drop(upload.directory);
                        let pages = pages?;
                        check_cancelled(&cancellation)?;
                        render(name, Engine::Waraqa, pages)
                    },
                )
                .await
            })
    }
}

fn load_waraqa_pool(
    cache_dir: &Path,
    runtime_path: Option<&Path>,
    limit: usize,
) -> anyhow::Result<WaraqaPool> {
    ensure!(limit >= 1, "Waraqa OCR needs room for at least one engine");
    let environment = crate::tools::onnx::environment(runtime_path)?;
    let directory = waraqa_models::model_dir(WaraqaModel::V1, cache_dir);
    let pool = EnginePool::new(
        limit,
        Box::new(move |()| {
            waraqa_models::verify(WaraqaModel::V1, &directory)
                .context("verifying Waraqa v1 models")?;
            let mut engine = Waraqa::load_with_environment(
                WaraqaModel::V1,
                &directory,
                &InferenceOptions {
                    threads: 1,
                    load_line_detector: true,
                    auto_orient: true,
                },
                &environment,
            )
            .context("loading Waraqa v1 ONNX sessions")?;
            // Blank page probes `lines.onnx` (returns early when no boxes are found), so probe
            // `v1.onnx` directly as well before accepting uploads.
            let blank = DynamicImage::ImageLuma8(GrayImage::from_pixel(128, 128, Luma([255])));
            engine
                .recognize_page(&blank)
                .context("probing Waraqa v1 line detector")?;
            engine
                .recognize_line(&blank, LineCrop::None)
                .context("probing Waraqa v1 recognizer")?;
            Ok(engine)
        }),
    );
    pool.warm(())?;
    Ok(pool)
}

fn recognize_waraqa(
    engine: &mut Waraqa,
    path: &Path,
    library: Option<&Path>,
    progress: &Progress<Document>,
    cancellation: &CancellationToken,
) -> anyhow::Result<Vec<String>> {
    check_cancelled(cancellation)?;
    let extension = extension(&path.to_string_lossy()).context("unsupported OCR file")?;
    if extension == "pdf" {
        let pdfium = load_pdfium(library).context("loading PDFium")?;
        let (document, total) = open_pdf_checked(&pdfium, path, Engine::Waraqa.max_pages())
            .map_err(|problem| match problem {
                DocumentProblem::TooManyPages(_) => anyhow::anyhow!("OCR exceeded the page limit"),
                _ => anyhow::anyhow!("opening PDF document"),
            })?;
        progress.pages(0, total);
        let mut pages = Vec::with_capacity(total);
        for index in 0..total {
            check_cancelled(cancellation)?;
            let image = render_pdf_page(&document, index)?;
            check_cancelled(cancellation)?;
            let recognized = engine
                .recognize_page(&image)
                .with_context(|| format!("recognizing PDF page {}", index + 1))?;
            pages.push(recognized.text());
            progress.pages(index + 1, total);
        }
        Ok(pages)
    } else {
        progress.pages(0, 1);
        let expected = if extension == "png" {
            ImageFormat::Png
        } else {
            ImageFormat::Jpeg
        };
        let image = decode_bounded_image(path, Some(expected))
            .map_err(|_| anyhow::anyhow!("decoding bounded image"))?;
        check_cancelled(cancellation)?;
        let image = bound_waraqa_image(image);
        check_cancelled(cancellation)?;
        let recognized = engine.recognize_page(&image).context("recognizing image")?;
        progress.pages(1, 1);
        Ok(vec![recognized.text()])
    }
}

fn open_pdf_checked<'a>(
    pdfium: &'a Pdfium,
    path: &Path,
    max_pages: usize,
) -> Result<(PdfDocument<'a>, usize), DocumentProblem> {
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|_| DocumentProblem::Unreadable)?;
    let pages = usize::try_from(document.pages().len()).map_err(|_| DocumentProblem::Unreadable)?;
    if pages > max_pages {
        return Err(DocumentProblem::TooManyPages(max_pages));
    }
    if pages == 0 {
        return Err(DocumentProblem::Unreadable);
    }
    Ok((document, pages))
}

fn render_pdf_page(document: &PdfDocument<'_>, index: usize) -> anyhow::Result<DynamicImage> {
    let index = i32::try_from(index).context("PDF page index out of range")?;
    let page = document.pages().get(index).context("loading PDF page")?;
    let width_pt = f64::from(page.width().value);
    let height_pt = f64::from(page.height().value);
    ensure!(
        width_pt.is_finite() && height_pt.is_finite() && width_pt > 0.0 && height_pt > 0.0,
        "PDF page has invalid dimensions"
    );
    let max_side = f64::from(WARAQA_MAX_SIDE);
    let scale = (WARAQA_PDF_DPI / 72.0).min(max_side / width_pt.max(height_pt));
    let width = (width_pt * scale).round().clamp(1.0, max_side);
    let height = (height_pt * scale).round().clamp(1.0, max_side);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped to [1.0, 2200.0] before conversion"
    )]
    let (width, height) = (width as i32, height as i32);
    let config = PdfRenderConfig::new().set_target_size(width, height);
    let bitmap = page
        .render_with_config(&config)
        .context("rendering PDF page")?;
    let image = bitmap.as_image().context("converting rendered PDF page")?;
    drop(bitmap);
    Ok(image)
}

fn decode_bounded_image(
    path: &Path,
    expected: Option<ImageFormat>,
) -> Result<DynamicImage, DocumentProblem> {
    let mut reader = ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|_| DocumentProblem::Unreadable)?;
    if let Some(expected) = expected
        && reader.format() != Some(expected)
    {
        return Err(DocumentProblem::WrongType);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_DECODE_BYTES);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| DocumentProblem::Unreadable)?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || width > MAX_IMAGE_SIDE
        || height > MAX_IMAGE_SIDE
        || u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS
        || decoder.total_bytes() > MAX_IMAGE_DECODE_BYTES
    {
        return Err(DocumentProblem::Unreadable);
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| DocumentProblem::Unreadable)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn bound_waraqa_image(image: DynamicImage) -> DynamicImage {
    if image.width().max(image.height()) <= WARAQA_MAX_SIDE {
        return image;
    }
    image.resize(WARAQA_MAX_SIDE, WARAQA_MAX_SIDE, FilterType::Triangle)
}

fn check_cancelled(cancellation: &CancellationToken) -> anyhow::Result<()> {
    if cancellation.is_cancelled() {
        bail!("OCR cancelled");
    }
    Ok(())
}

pub fn extension(name: &str) -> Option<String> {
    let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS
        .contains(&extension.as_str())
        .then_some(extension)
}

pub fn download_name(name: &str) -> String {
    super::download_name(name, "document")
}

fn check_document(
    path: &Path,
    library: Option<&Path>,
    max_pages: usize,
) -> Result<(), DocumentProblem> {
    let size = std::fs::metadata(path)
        .map_err(|_| DocumentProblem::Unreadable)?
        .len();
    if size > MAX_UPLOAD_BYTES {
        return Err(DocumentProblem::TooLarge);
    }
    let extension = extension(&path.to_string_lossy()).ok_or(DocumentProblem::WrongType)?;
    if extension == "pdf" {
        let pdfium = load_pdfium(library).map_err(|_| DocumentProblem::Unreadable)?;
        open_pdf_checked(&pdfium, path, max_pages)?;
    } else {
        let expected = if extension == "png" {
            ImageFormat::Png
        } else {
            ImageFormat::Jpeg
        };
        let _image = decode_bounded_image(path, Some(expected))?;
    }
    Ok(())
}

/// Uses the same explicit / executable-adjacent / system search as tahweel. `PDFium` keeps
/// its bindings for the process lifetime, shared by preflight checks and pipeline runs.
fn load_pdfium(explicit: Option<&Path>) -> Result<Pdfium, PdfiumError> {
    let initialized = |bindings| match bindings {
        Ok(bindings) => Ok(Pdfium::new(bindings)),
        Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Ok(Pdfium::default()),
        Err(error) => Err(error),
    };
    if let Some(path) = explicit {
        return initialized(Pdfium::bind_to_library(path));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(directory) = executable.parent()
        && let Ok(pdfium) = initialized(Pdfium::bind_to_library(
            Pdfium::pdfium_platform_library_name_at_path(directory),
        ))
    {
        return Ok(pdfium);
    }
    initialized(Pdfium::bind_to_system_library())
}

#[derive(Default)]
struct PageProgress {
    done: usize,
    total: usize,
}

impl PageProgress {
    fn update(&mut self, event: &Event) -> bool {
        match event {
            Event::DocumentStarted { pages, .. } => self.total = *pages,
            Event::PageRecognized { .. } => self.done += 1,
            _ => return false,
        }
        true
    }
}

fn render(name: String, engine: Engine, pages: Vec<String>) -> anyhow::Result<Document> {
    let writer = OutputWriter::new();
    Ok(Document {
        name,
        engine,
        text: writer.render(Format::Txt, &pages)?,
        docx: writer.render(Format::Docx, &pages)?,
        json: writer.render(Format::Json, &pages)?,
        pages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        let len = u32::try_from(data.len()).unwrap();
        out.extend_from_slice(&len.to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
    }

    /// Builds a valid, fully decodable solid-zero PNG of arbitrary dimensions and depth without
    /// allocating an uncompressed pixel buffer in the test process.
    fn valid_zero_png(width: u32, height: u32, bit_depth: u8, color_type: u8) -> Vec<u8> {
        let channels: u64 = match color_type {
            0 => 1,
            6 => 4,
            _ => unreachable!("unsupported test PNG color type"),
        };
        let row_bytes = 1 + u64::from(width) * channels * u64::from(bit_depth) / 8;
        let total_raw = row_bytes * u64::from(height);

        let mut zlib = Vec::with_capacity(usize::try_from(total_raw / 150 + 64).unwrap());
        zlib.extend_from_slice(&[0x78, 0x01]);
        let mut bit_buf = 0_u32;
        let mut bit_count = 0_u32;
        let push = |buf: &mut Vec<u8>, bit_buf: &mut u32, bit_count: &mut u32, val: u32, n: u32| {
            *bit_buf |= val << *bit_count;
            *bit_count += n;
            while *bit_count >= 8 {
                buf.push((*bit_buf & 0xff) as u8);
                *bit_buf >>= 8;
                *bit_count -= 8;
            }
        };
        // BFINAL=1, BTYPE=01 (fixed Huffman).
        push(&mut zlib, &mut bit_buf, &mut bit_count, 0b011, 3);
        if total_raw > 0 {
            // Literal 0: 8-bit fixed Huffman code 0x30 (00110000 MSB-first -> 0x0c LSB-first).
            push(&mut zlib, &mut bit_buf, &mut bit_count, 0x0c, 8);
            let mut rem = total_raw - 1;
            // Length 258 (symbol 285: 0xc5 MSB-first -> 0xa3 LSB-first) + distance 1 (0b00000).
            while rem >= 258 {
                push(&mut zlib, &mut bit_buf, &mut bit_count, 0x00a3, 13);
                rem -= 258;
            }
            for _ in 0..rem {
                push(&mut zlib, &mut bit_buf, &mut bit_count, 0x0c, 8);
            }
        }
        // End-of-block (symbol 256: 7 zero bits).
        push(&mut zlib, &mut bit_buf, &mut bit_count, 0, 7);
        if bit_count > 0 {
            zlib.push((bit_buf & 0xff) as u8);
        }
        let adler = (u32::try_from(total_raw % 65_521).unwrap() << 16) | 1;
        zlib.extend_from_slice(&adler.to_be_bytes());

        let mut out = Vec::with_capacity(zlib.len() + 64);
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[bit_depth, color_type, 0, 0, 0]);
        png_chunk(&mut out, *b"IHDR", &ihdr);
        png_chunk(&mut out, *b"IDAT", &zlib);
        png_chunk(&mut out, *b"IEND", &[]);
        out
    }

    #[test]
    fn decode_bounded_image_enforces_side_pixel_and_byte_limits_on_valid_pngs() {
        let dir = tempfile::tempdir().unwrap();

        // Positive controls prove valid fixtures at/below every limit decode cleanly.
        let ok_rgba16 = dir.path().join("ok_rgba16.png");
        std::fs::write(&ok_rgba16, valid_zero_png(4, 4, 16, 6)).unwrap();
        let decoded_rgba16 = decode_bounded_image(&ok_rgba16, Some(ImageFormat::Png)).unwrap();
        assert_eq!((decoded_rgba16.width(), decoded_rgba16.height()), (4, 4));
        assert_eq!(decoded_rgba16.color(), image::ColorType::Rgba16);

        let max_side_ok = dir.path().join("max_side_ok.png");
        std::fs::write(&max_side_ok, valid_zero_png(MAX_IMAGE_SIDE, 1, 8, 0)).unwrap();
        let decoded_wide = decode_bounded_image(&max_side_ok, Some(ImageFormat::Png)).unwrap();
        assert_eq!(
            (decoded_wide.width(), decoded_wide.height()),
            (MAX_IMAGE_SIDE, 1)
        );

        // Side limit exceeded (> 16,384 px) on a valid PNG.
        let wide = dir.path().join("wide.png");
        std::fs::write(&wide, valid_zero_png(MAX_IMAGE_SIDE + 1, 1, 8, 0)).unwrap();
        assert_eq!(
            decode_bounded_image(&wide, Some(ImageFormat::Png)).unwrap_err(),
            DocumentProblem::Unreadable
        );

        // Pixel limit exceeded (49 MP > 40 MP) while decoded bytes (49 MB) stay under 256 MiB.
        let too_many_pixels = dir.path().join("bomb.png");
        std::fs::write(&too_many_pixels, valid_zero_png(7_000, 7_000, 8, 0)).unwrap();
        assert_eq!(
            decode_bounded_image(&too_many_pixels, Some(ImageFormat::Png)).unwrap_err(),
            DocumentProblem::Unreadable
        );

        // Decoded byte limit exceeded on a valid 7,500x4,500 RGBA16 PNG (33.75 MP <= 40 MP,
        // both sides <= 16,384, but 270,000,000 bytes > 256 MiB).
        let rgba16_too_large = dir.path().join("rgba16_270mb.png");
        std::fs::write(&rgba16_too_large, valid_zero_png(7_500, 4_500, 16, 6)).unwrap();
        assert_eq!(
            decode_bounded_image(&rgba16_too_large, Some(ImageFormat::Png)).unwrap_err(),
            DocumentProblem::Unreadable
        );
    }

    #[test]
    fn bound_waraqa_image_scales_large_uploads_to_max_side_preserving_aspect() {
        let large = DynamicImage::ImageLuma8(GrayImage::from_pixel(4_400, 2_200, Luma([255])));
        let bounded = bound_waraqa_image(large);
        assert_eq!(
            (bounded.width(), bounded.height()),
            (WARAQA_MAX_SIDE, 1_100)
        );

        let small = DynamicImage::ImageLuma8(GrayImage::from_pixel(800, 600, Luma([255])));
        let unchanged = bound_waraqa_image(small);
        assert_eq!((unchanged.width(), unchanged.height()), (800, 600));

        let extreme = DynamicImage::ImageLuma8(GrayImage::from_pixel(16_000, 20, Luma([255])));
        let bounded_extreme = bound_waraqa_image(extreme);
        assert_eq!(bounded_extreme.width(), WARAQA_MAX_SIDE);
        assert!(bounded_extreme.height() >= 1 && bounded_extreme.height() <= 10);
    }

    #[test]
    fn decode_bounded_image_applies_jpeg_exif_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        let mut raw_jpeg = std::io::Cursor::new(Vec::new());
        GrayImage::from_pixel(40, 20, Luma([200]))
            .write_to(&mut raw_jpeg, ImageFormat::Jpeg)
            .unwrap();
        let bytes = raw_jpeg.into_inner();
        assert_eq!(&bytes[..2], b"\xff\xd8");
        // APP1 EXIF header with TIFF Orientation = 6 (Rotate 90° CW): 40x20 -> 20x40.
        let exif: &[u8] = &[
            0xff, 0xe1, 0x00, 0x22, // APP1, length 34
            b'E', b'x', b'i', b'f', 0x00, 0x00, // Exif\0\0
            b'M', b'M', 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08, // Big-endian TIFF, IFD0 @ 8
            0x00, 0x01, // 1 entry
            0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00,
            0x00, // Orientation=6
            0x00, 0x00, 0x00, 0x00, // next IFD = 0
        ];
        let mut oriented = Vec::with_capacity(bytes.len() + exif.len());
        oriented.extend_from_slice(&bytes[..2]);
        oriented.extend_from_slice(exif);
        oriented.extend_from_slice(&bytes[2..]);
        std::fs::write(&path, oriented).unwrap();

        let decoded = decode_bounded_image(&path, Some(ImageFormat::Jpeg)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (20, 40));
    }
}
