//! PDF and image OCR through Google Drive (Tahweel) and local Waraqa v1 CPU models.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context, bail, ensure};
use image::{DynamicImage, GrayImage, Luma};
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
/// Maximum rendered page side in pixels for Waraqa PDF pages.
const WARAQA_PDF_MAX_SIDE: f64 = 2_200.0;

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
    job_engines: Arc<Mutex<HashMap<JobId, Engine>>>,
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
            queue: Queue::new(super::limits(), slots).with_tool("ocr"),
            recognizer: Arc::default(),
            waraqa: Arc::default(),
            waraqa_init: Arc::new(Semaphore::new(1)),
            job_engines: Arc::default(),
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
        self.job_engines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .copied()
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
        let id = reservation.id().clone();
        {
            let mut engines = self
                .job_engines
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            engines.retain(|job_id, _| self.queue.contains(job_id));
            engines.insert(id.clone(), engine);
        }
        let result = match engine {
            Engine::Drive => self.submit_drive(reservation, upload, name),
            Engine::Waraqa => self.submit_waraqa(reservation, upload, name),
        };
        if result.is_err() {
            self.job_engines
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
        }
        result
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
        let image = image::ImageReader::open(path)
            .context("opening image")?
            .with_guessed_format()
            .context("detecting image format")?
            .decode()
            .context("decoding image")?;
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
    let scale = (WARAQA_PDF_DPI / 72.0).min(WARAQA_PDF_MAX_SIDE / width_pt.max(height_pt));
    let width = (width_pt * scale).round().clamp(1.0, WARAQA_PDF_MAX_SIDE);
    let height = (height_pt * scale).round().clamp(1.0, WARAQA_PDF_MAX_SIDE);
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
        let reader = image::ImageReader::open(path)
            .and_then(image::ImageReader::with_guessed_format)
            .map_err(|_| DocumentProblem::Unreadable)?;
        let expected = if extension == "png" {
            image::ImageFormat::Png
        } else {
            image::ImageFormat::Jpeg
        };
        if reader.format() != Some(expected) {
            return Err(DocumentProblem::WrongType);
        }
        reader.decode().map_err(|_| DocumentProblem::Unreadable)?;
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
