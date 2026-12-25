//! Text shown to visitors, in Arabic and English. Arabic is the default; a cookie remembers
//! the visitor's choice.

use topcoat::context::Cx;
use topcoat::cookie::{Cookies, cookies};

use crate::queue::Rejection;
use crate::tools::diacritization::{MAX_TEXT_CHARACTERS, Model, Problem};
use crate::tools::ocr::{DocumentProblem, Engine};
use crate::tools::transcription::{AudioProblem, Engine as AudioEngine, MAX_DURATION};
use crate::tools::{KEEP_FINISHED, MAX_UPLOAD_BYTES};

/// The cookie holding the visitor's language.
pub const COOKIE: &str = "lang";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    Ar,
    En,
}

impl Locale {
    pub const ALL: [Self; 2] = [Self::Ar, Self::En];

    /// The visitor's language: the one they chose, or Arabic.
    pub fn of(cx: &Cx) -> Self {
        cookies(cx)
            .get(COOKIE)
            .and_then(|cookie| Self::from_code(cookie.value()))
            .unwrap_or(Self::Ar)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|locale| locale.code() == code)
    }

    /// The language's code, for `lang` attributes and the cookie.
    pub fn code(self) -> &'static str {
        match self {
            Self::Ar => "ar",
            Self::En => "en",
        }
    }

    /// The direction of text in this language, for `dir` attributes.
    pub fn dir(self) -> &'static str {
        match self {
            Self::Ar => "rtl",
            Self::En => "ltr",
        }
    }

    pub fn text(self) -> &'static Text {
        match self {
            Self::Ar => &AR,
            Self::En => &EN,
        }
    }

    /// The locale of link previews, in Open Graph's form.
    pub fn og_locale(self) -> &'static str {
        match self {
            Self::Ar => "ar_AR",
            Self::En => "en_US",
        }
    }

    /// A page's `<title>`: its own name, then the site's.
    pub fn page_title(self, page: &str) -> String {
        format!("{page} — {}", self.text().site_name)
    }

    /// The transcription tool's description for search results and link previews.
    pub fn transcription_summary(self) -> String {
        match self {
            Self::Ar => format!(
                "فرّغ تسجيلاتك الصوتية بصيغة MP3 أو M4A إلى نص مكتوب وملف ترجمة SRT، مجانًا ودون حساب. حتى {} ميغابايت و{} ساعات.",
                max_megabytes(),
                max_hours()
            ),
            Self::En => format!(
                "Transcribe MP3 and M4A recordings into text and SRT subtitles, free and with no account. Up to {} MB and {} hours.",
                max_megabytes(),
                max_hours()
            ),
        }
    }

    pub fn rejection(self, rejection: Rejection) -> &'static str {
        let text = &self.text().transcription;
        match rejection {
            Rejection::Closed => text.closed,
            Rejection::Full => text.full,
            Rejection::ActiveJob => text.active_job,
            Rejection::NoReservation => text.no_reservation,
        }
    }

    pub fn transcription_gap(self, start: &str, end: &str) -> String {
        match self {
            Self::Ar => format!("[لم يُفرّغ {start}–{end}]"),
            Self::En => format!("[Untranscribed {start}–{end}]"),
        }
    }

    pub fn audio_problem(self, problem: AudioProblem) -> String {
        let text = &self.text().transcription;
        match problem {
            AudioProblem::Missing => text.missing.to_owned(),
            AudioProblem::WrongType => text.wrong_type.to_owned(),
            AudioProblem::Unreadable => text.unreadable.to_owned(),
            AudioProblem::TooLarge(engine) => self.audio_too_large(engine),
            AudioProblem::TooLong(engine) => {
                let duration = self.audio_duration(engine);
                match self {
                    Self::Ar => format!("مدة التسجيل أطول من {duration}."),
                    Self::En => format!("The recording is longer than {duration}."),
                }
            }
            AudioProblem::InvalidModel => text.choose_model.into(),
            AudioProblem::ModelUnavailable => text.model_unavailable.into(),
        }
    }

    /// The message for a file over the size limit; also used by the upload page's own check.
    pub fn too_large(self) -> String {
        match self {
            Self::Ar => format!("حجم الملف أكبر من {} ميغابايت.", max_megabytes()),
            Self::En => format!("The file is larger than {} MB.", max_megabytes()),
        }
    }

    pub fn audio_engine(engine: AudioEngine) -> &'static str {
        match engine {
            AudioEngine::Wit => "Wit.ai",
            AudioEngine::TinyAsr => "TinyASR",
        }
    }

    pub fn audio_duration(self, engine: AudioEngine) -> String {
        let seconds = engine.max_duration().as_secs();
        match (self, engine) {
            (Self::Ar, AudioEngine::Wit) => format!("{} ساعات", seconds / 3600),
            (Self::En, AudioEngine::Wit) => format!("{} hours", seconds / 3600),
            (Self::Ar, AudioEngine::TinyAsr) => format!("{} دقائق", seconds / 60),
            (Self::En, AudioEngine::TinyAsr) => format!("{} minutes", seconds / 60),
        }
    }

    pub fn upload_limits(self, engine: AudioEngine) -> String {
        let size = max_megabytes();
        let duration = self.audio_duration(engine);
        match (self, engine) {
            (Self::Ar, AudioEngine::Wit) => {
                format!("ملف MP3 أو M4A، حتى {size} ميغابايت و{duration}.")
            }
            (Self::En, AudioEngine::Wit) => format!("MP3 or M4A, up to {size} MB and {duration}."),
            (Self::Ar, AudioEngine::TinyAsr) => {
                format!("تسجيل عربي بصيغة MP3 أو M4A، حتى {size} ميغابايت و{duration}.")
            }
            (Self::En, AudioEngine::TinyAsr) => {
                format!("Arabic MP3 or M4A, up to {size} MB and {duration}.")
            }
        }
    }

    pub fn audio_too_large(self, engine: AudioEngine) -> String {
        if engine == AudioEngine::TinyAsr {
            return self.too_large();
        }
        match self {
            Self::Ar => format!(
                "{} صدّره بصيغة MP3 بمعدل 64 كيلوبت في الثانية وبقناة واحدة (Mono)، فيبقى الكلام واضحًا ويتسع الحد لتسجيل يصل إلى {} ساعات.",
                self.too_large(),
                max_hours()
            ),
            Self::En => format!(
                "{} Re-export it as MP3 at 64 kbps, mono: speech stays clear, and up to {} hours fits.",
                self.too_large(),
                max_hours()
            ),
        }
    }

    pub fn audio_privacy(self, engine: Option<AudioEngine>) -> String {
        let retention = match self {
            Self::Ar => format!(
                "نحذف الملف الصوتي فور انتهاء التفريغ، ونحذف النص بعد {} دقيقة.",
                keep_minutes()
            ),
            Self::En => format!(
                "We delete your audio as soon as the transcription ends, and the transcript after {} minutes.",
                keep_minutes()
            ),
        };
        match (self, engine) {
            (_, None) => retention,
            (Self::Ar, Some(AudioEngine::Wit)) => {
                format!("نرسل مقاطع من تسجيلك إلى Wit.ai لتفريغها. {retention}")
            }
            (Self::En, Some(AudioEngine::Wit)) => {
                format!("We send audio clips to Wit.ai for transcription. {retention}")
            }
            (Self::Ar, Some(AudioEngine::TinyAsr)) => format!(
                "نفرّغ تسجيلك على خادمنا باستخدام TinyASR دون إرساله إلى طرف ثالث. {retention}"
            ),
            (Self::En, Some(AudioEngine::TinyAsr)) => format!(
                "We transcribe your audio on our server with TinyASR without sending it to a third party. {retention}"
            ),
        }
    }

    pub fn waiting(self, position: usize) -> String {
        match self {
            Self::Ar => format!("ملفك في الطابور، وترتيبك {position}."),
            Self::En => format!("Your file is in the queue, at position {position}."),
        }
    }

    pub fn percent(self, percent: u8) -> String {
        match self {
            Self::Ar => format!("{percent}٪"),
            Self::En => format!("{percent}%"),
        }
    }

    pub fn ocr_rejection(self, rejection: Rejection) -> &'static str {
        let text = &self.text().ocr;
        match rejection {
            Rejection::Closed => text.closed,
            Rejection::Full => text.full,
            Rejection::ActiveJob => text.active_job,
            Rejection::NoReservation => text.no_reservation,
        }
    }

    pub fn document_problem(self, problem: DocumentProblem) -> String {
        let text = &self.text().ocr;
        match problem {
            DocumentProblem::Missing => text.missing.into(),
            DocumentProblem::WrongType => text.wrong_type.into(),
            DocumentProblem::Unreadable => text.unreadable.into(),
            DocumentProblem::TooLarge => self.too_large(),
            DocumentProblem::TooManyPages(max_pages) => match self {
                Self::Ar => format!("الملف يتجاوز الحد الأقصى البالغ {max_pages} صفحة."),
                Self::En => format!("The file exceeds the {max_pages}-page limit."),
            },
        }
    }

    pub fn ocr_engine(self, engine: Engine) -> &'static str {
        let text = &self.text().ocr;
        match engine {
            Engine::Drive => text.drive,
            Engine::Waraqa => text.waraqa,
        }
    }

    pub fn ocr_privacy(self, engine: Engine) -> String {
        let minutes = keep_minutes();
        match (self, engine) {
            (Self::Ar, Engine::Drive) => format!(
                "نرسل الصفحات إلى Google Drive لاستخراج النص ونحذفها منه فورًا بعد ذلك. نحذف ملفك عند انتهاء المهمة، والنتائج بعد {minutes} دقيقة."
            ),
            (Self::Ar, Engine::Waraqa) => format!(
                "تُعالَج الصفحات على خادمنا بنموذج ورقة دون إرسالها إلى طرف ثالث. نحذف ملفك عند انتهاء المهمة، والنتائج بعد {minutes} دقيقة."
            ),
            (Self::En, Engine::Drive) => format!(
                "Pages are sent to Google Drive for OCR and deleted right afterward. We delete your upload when the job ends and results after {minutes} minutes."
            ),
            (Self::En, Engine::Waraqa) => format!(
                "Pages are processed on our server with Waraqa without sending them to a third party. We delete your upload when the job ends and results after {minutes} minutes."
            ),
        }
    }

    /// Engine-neutral retention note for reserved OCR jobs whose engine has not been recorded yet.
    pub fn ocr_privacy_pending(self) -> String {
        let minutes = keep_minutes();
        match self {
            Self::Ar => {
                format!("نحذف ملفك عند انتهاء المهمة، والنتائج بعد {minutes} دقيقة.")
            }
            Self::En => format!(
                "We delete your upload when the job ends and results after {minutes} minutes."
            ),
        }
    }

    pub fn ocr_limits(self, engine: Engine) -> String {
        let megabytes = max_megabytes();
        let pages = engine.max_pages();
        match self {
            Self::Ar => {
                let note = match engine {
                    Engine::Drive => "نتعرّف على اللغة تلقائيًا.",
                    Engine::Waraqa => "مخصّص للعربية ويحافظ على التشكيل.",
                };
                format!("PDF أو JPG أو PNG، حتى {megabytes} ميغابايت و{pages} صفحة. {note}")
            }
            Self::En => {
                let note = match engine {
                    Engine::Drive => "Automatic language detection.",
                    Engine::Waraqa => "Arabic with diacritics.",
                };
                format!("PDF, JPG or PNG · {megabytes} MB · {pages} pages. {note}")
            }
        }
    }

    pub fn pages_done(self, done: usize, total: usize) -> String {
        match self {
            Self::Ar => format!("اكتملت {done} من {total} صفحة"),
            Self::En => format!("{done} of {total} pages complete"),
        }
    }

    pub fn page_number(self, number: usize) -> String {
        match self {
            Self::Ar => format!("الصفحة {number}"),
            Self::En => format!("Page {number}"),
        }
    }

    pub fn diacritization_rejection(self, rejection: Rejection) -> &'static str {
        let text = &self.text().diacritization;
        match rejection {
            Rejection::Closed => text.closed,
            Rejection::Full => text.full,
            Rejection::ActiveJob => text.active_job,
            Rejection::NoReservation => text.no_reservation,
        }
    }

    pub fn diacritization_problem(self, problem: Problem) -> String {
        let text = &self.text().diacritization;
        match problem {
            Problem::Missing => text.missing.into(),
            Problem::WrongType => text.wrong_type.into(),
            Problem::TooLarge => self.too_large(),
            Problem::InvalidUtf8 => text.invalid_utf8.into(),
            Problem::InvalidDocx => text.invalid_docx.into(),
            Problem::UnsupportedDocx => text.unsupported_docx.into(),
            Problem::DocxLimits => text.docx_limits.into(),
            Problem::TextTooLong => self.diacritization_text_limit(),
            Problem::Unreadable => text.unreadable.into(),
        }
    }

    pub fn diacritization_model(self, model: Model) -> &'static str {
        let text = &self.text().diacritization;
        match model {
            Model::Shakkelha => text.shakkelha,
            Model::Catt => text.catt,
        }
    }

    pub fn diacritization_text_limit(self) -> String {
        match self {
            Self::Ar => {
                format!("أدخل نصًا لا يتجاوز {MAX_TEXT_CHARACTERS} حرفًا، بما فيها الحركات والمسافات.")
            }
            Self::En => format!(
                "Enter up to {MAX_TEXT_CHARACTERS} characters, including diacritics and spaces."
            ),
        }
    }

    pub fn diacritization_count(self, count: usize) -> String {
        self.text()
            .diacritization
            .character_count
            .replace("{count}", &count.to_string())
            .replace("{max}", &MAX_TEXT_CHARACTERS.to_string())
    }

    pub fn document_hint(self) -> String {
        let mb = max_megabytes();
        match self {
            Self::Ar => format!("TXT بترميز UTF-8 أو DOCX، حتى {mb} ميغابايت."),
            Self::En => format!("UTF-8 TXT or DOCX, up to {mb} MB."),
        }
    }

    pub fn diacritization_limits(self) -> String {
        match self {
            Self::Ar => format!(
                "ملف TXT بترميز UTF-8 أو DOCX واحد، حتى {} ميغابايت. يحتفظ الملف المشكول بصيغته الأصلية. ملفات DOC غير مدعومة، وقد تحتاج مستندات Word الكبيرة أو المعقدة إلى التقسيم.",
                max_megabytes()
            ),
            Self::En => format!(
                "One UTF-8 TXT or DOCX file, up to {} MB. The diacritized file keeps its format. DOC files are not supported, and large or complex Word documents may need to be split.",
                max_megabytes()
            ),
        }
    }

    pub fn diacritization_waiting(self, position: usize) -> String {
        match self {
            Self::Ar => format!("طلبك في الطابور، وترتيبك {position}."),
            Self::En => format!("Your request is in the queue, at position {position}."),
        }
    }

    pub fn diacritization_privacy(self) -> String {
        match self {
            Self::Ar => format!(
                "تُعالَج النصوص والملفات على خادمنا. نحذف الأصل والنتيجة بعد {} دقيقة من انتهاء المهمة.",
                keep_minutes()
            ),
            Self::En => format!(
                "Text and documents are processed on our server. We delete the original and result {} minutes after the job ends.",
                keep_minutes()
            ),
        }
    }
}

fn max_megabytes() -> u64 {
    MAX_UPLOAD_BYTES / 1_000_000
}

fn max_hours() -> u64 {
    MAX_DURATION.as_secs() / 3600
}

fn keep_minutes() -> u64 {
    KEEP_FINISHED.as_secs() / 60
}

/// Labels shared by the tool pages and their worked examples.
pub struct Desk {
    pub help: &'static str,
    pub using: &'static str,
    pub close: &'static str,
    pub try_example: &'static str,
    pub example: &'static str,
    pub sample: &'static str,
    pub title: &'static str,
    pub insert: &'static str,
    pub clear: &'static str,
    pub play: &'static str,
    pub pause: &'static str,
    pub seek: &'static str,
    pub play_from: &'static str,
    pub play_error: &'static str,
    pub next: &'static str,
    pub previous: &'static str,
    pub lens: &'static str,
    pub keys: &'static str,
    pub hide_marks: &'static str,
    pub show_marks: &'static str,
    pub color: &'static str,
    pub repeat: &'static str,
    pub original: &'static str,
    pub copy: &'static str,
    pub try_help: &'static str,
    pub save_help: &'static str,
    pub save: &'static str,
    pub privacy: &'static str,
    pub pages: &'static str,
    pub limit: &'static str,
    pub example_error: &'static str,
    pub audio: ToolText,
    pub scan: ToolText,
    pub vowels: ToolText,
}

pub struct ToolText {
    pub nav: &'static str,
    pub heading: &'static str,
    pub sub: &'static str,
    pub kind: &'static str,
    pub more: &'static str,
    pub usage: &'static str,
}

pub struct Text {
    pub all_tools: &'static str,
    /// This language's name, written in it, for the language switch.
    pub name: &'static str,
    /// The site's name in this language.
    pub site_name: &'static str,
    /// The logo link's accessible name.
    pub home_label: &'static str,
    pub skip_to_main: &'static str,
    pub tagline: &'static str,
    /// The site's description for search results and link previews.
    pub description: &'static str,
    /// What the link-preview image shows.
    pub preview_alt: &'static str,
    pub free: &'static str,
    pub tools_title: &'static str,
    pub initiative_before: &'static str,
    pub initiative_name: &'static str,
    pub desk: Desk,
    pub not_found_title: &'static str,
    pub not_found: &'static str,
    pub back_home: &'static str,
    pub transcription: TranscriptionText,
    pub ocr: OcrText,
    pub diacritization: DiacritizationText,
    pub cancelled_user: &'static str,
    pub review: ReviewText,
    pub workspace: WorkspaceText,
}

/// Search and transcript review controls shared by result viewers.
pub struct ReviewText {
    pub search_transcript: &'static str,
    pub search_text: &'static str,
    pub ignore_marks: &'static str,
    pub ignore_tatweel: &'static str,
    /// The announced position of the active match.
    pub match_count: &'static str,
    /// The same position as the search field shows it, in short.
    pub match_short: &'static str,
    pub no_matches: &'static str,
    pub previous_match: &'static str,
    pub next_match: &'static str,
    pub clear_search: &'static str,
    pub searching: &'static str,
    pub search_unavailable: &'static str,
    pub copy_all: &'static str,
    /// Opens the menu of a result's downloads, or names its only download.
    pub download: &'static str,
    /// The accessible name of a cue's Copy button, whose visible label is `copy`.
    pub copy_cue: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub copy_failed: &'static str,
    pub copy_label: &'static str,
    pub copy_close: &'static str,
    pub show_timestamps: &'static str,
    pub go_to_cue: &'static str,
    pub cue_at: &'static str,
}

/// Persistent workspace controls and lifecycle messages.
pub struct WorkspaceText {
    pub reserving: &'static str,
    pub validating: &'static str,
    pub observing: &'static str,
    pub delayed: &'static str,
    pub retry_observation: &'static str,
    pub recovery: &'static str,
    pub view_result: &'static str,
    pub previous_result: &'static str,
    pub previous_model: &'static str,
    pub remove_file: &'static str,
    pub bytes: &'static str,
    pub kilobytes: &'static str,
    pub megabytes: &'static str,
    pub language_reload: &'static str,
    pub source_needed: &'static str,
    pub missing: &'static str,
    pub result: &'static str,
}

/// Fixed text of the transcription tool.
pub struct TranscriptionText {
    pub model: &'static str,
    pub choose_model: &'static str,
    pub model_unavailable: &'static str,
    pub partial_unavailable: &'static str,
    pub output_formats: &'static str,
    pub name: &'static str,
    pub transcript_title: &'static str,
    pub file_label: &'static str,
    pub choose_file: &'static str,
    pub submit: &'static str,
    pub uploading: &'static str,
    pub upload_failed: &'static str,
    pub needs_javascript: &'static str,
    pub keep_open: &'static str,
    pub reserved: &'static str,
    pub running: &'static str,
    pub done: &'static str,
    pub download_text: &'static str,
    pub partial: &'static str,
    pub partial_text: &'static str,
    pub partial_srt: &'static str,
    pub damaged: &'static str,
    pub download_srt: &'static str,
    pub no_speech: &'static str,
    pub failed: &'static str,
    pub cancelled_unwatched: &'static str,
    pub cancelled_shutdown: &'static str,
    pub another: &'static str,
    pub closed: &'static str,
    pub full: &'static str,
    pub active_job: &'static str,
    pub back_to_job: &'static str,
    pub no_reservation: &'static str,
    pub missing: &'static str,
    pub wrong_type: &'static str,
    /// A chosen file of the wrong type, named by `{name}`.
    pub wrong_file: &'static str,
    pub unreadable: &'static str,
}

/// Fixed text of the OCR tool.
pub struct OcrText {
    pub review: OcrReviewText,
    pub name: &'static str,
    pub description: &'static str,
    pub output_formats: &'static str,
    pub model: &'static str,
    pub drive: &'static str,
    pub waraqa: &'static str,
    pub choose_model: &'static str,
    pub model_unavailable: &'static str,
    pub partial_unavailable: &'static str,
    pub preview_title: &'static str,
    pub file_label: &'static str,
    pub choose_file: &'static str,
    pub submit: &'static str,
    pub uploading: &'static str,
    pub upload_failed: &'static str,
    pub needs_javascript: &'static str,
    pub keep_open: &'static str,
    pub reserved: &'static str,
    pub running: &'static str,
    pub done: &'static str,
    pub download_text: &'static str,
    pub download_docx: &'static str,
    pub download_json: &'static str,
    pub no_text: &'static str,
    pub failed: &'static str,
    pub cancelled_unwatched: &'static str,
    pub cancelled_shutdown: &'static str,
    pub another: &'static str,
    pub closed: &'static str,
    pub full: &'static str,
    pub active_job: &'static str,
    pub back_to_job: &'static str,
    pub no_reservation: &'static str,
    pub missing: &'static str,
    pub wrong_type: &'static str,
    /// A chosen file of the wrong type, named by `{name}`.
    pub wrong_file: &'static str,
    pub unreadable: &'static str,
    pub unavailable: &'static str,
}

/// OCR review controls and local preview messages.
#[derive(serde::Serialize)]
pub struct OcrReviewText {
    pub source_title: &'static str,
    pub text_title: &'static str,
    pub view_label: &'static str,
    pub source_view: &'static str,
    pub text_view: &'static str,
    pub previous_page: &'static str,
    pub next_page: &'static str,
    pub page_label: &'static str,
    pub page_of: &'static str,
    pub page_position: &'static str,
    pub page_name: &'static str,
    pub page_error: &'static str,
    pub fit_width: &'static str,
    pub fit_page: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub zoom_label: &'static str,
    pub copy_page: &'static str,
    pub source_missing: &'static str,
    pub source_confirm: &'static str,
    pub source_file: &'static str,
    pub source_attach: &'static str,
    pub source_local: &'static str,
    pub source_browser: &'static str,
    pub source_loading: &'static str,
    pub source_failed: &'static str,
    pub source_mismatch: &'static str,
    pub source_required: &'static str,
    pub all_blank: &'static str,
}

/// Fixed text of the Arabic diacritization tool, including messages used by its script.
pub struct DiacritizationText {
    pub name: &'static str,
    pub description: &'static str,
    pub input_formats: &'static str,
    pub output_formats: &'static str,
    pub input_mode: &'static str,
    pub text_mode: &'static str,
    pub document_mode: &'static str,
    pub model: &'static str,
    pub shakkelha: &'static str,
    pub catt: &'static str,
    pub choose_model: &'static str,
    pub model_unavailable: &'static str,
    pub source_label: &'static str,
    pub placeholder: &'static str,
    pub character_count: &'static str,
    pub text_missing: &'static str,
    pub result_label: &'static str,
    pub submit_text: &'static str,
    pub submit_document: &'static str,
    pub file_label: &'static str,
    pub choose_file: &'static str,
    pub uploading: &'static str,
    pub submitting: &'static str,
    pub upload_failed: &'static str,
    pub needs_javascript: &'static str,
    pub keep_open: &'static str,
    pub reserved: &'static str,
    pub running: &'static str,
    pub done: &'static str,
    pub failed: &'static str,
    pub cancelled_unwatched: &'static str,
    pub cancelled_shutdown: &'static str,
    pub cancel: &'static str,
    pub cancelling: &'static str,
    pub cancel_failed: &'static str,
    pub download_text: &'static str,
    pub download_docx: &'static str,
    pub download_original: &'static str,
    pub another: &'static str,
    /// Shown by the count while the text already has diacritics.
    pub marks_note: &'static str,
    pub closed: &'static str,
    pub full: &'static str,
    pub active_job: &'static str,
    pub back_to_job: &'static str,
    pub no_reservation: &'static str,
    pub missing: &'static str,
    pub wrong_type: &'static str,
    /// A chosen file of the wrong type, named by `{name}`.
    pub wrong_file: &'static str,
    pub invalid_utf8: &'static str,
    pub invalid_docx: &'static str,
    pub unsupported_docx: &'static str,
    pub docx_limits: &'static str,
    pub unreadable: &'static str,
    pub unavailable: &'static str,
}

// Preserve the requested Arabic model spelling and its combining-mark order.
#[allow(clippy::unicode_not_nfc)]
static AR: Text = Text {
    all_tools: "كل الأدوات",
    name: "العربية",
    site_name: "أدوات العربية",
    home_label: "الصفحة الرئيسية",
    skip_to_main: "انتقل إلى المحتوى الرئيسي",
    tagline: "أدوات مجانية للغة العربية",
    description: "أدوات مجانية لتفريغ الصوت واستخراج النص من ملفات PDF والصور وتشكيل النص العربي، دون حساب أو تثبيت.",
    preview_alt: "شعار أدوات العربية، وتحته: أدوات مجانية للغة العربية. تفريغ الصوت · استخراج النص من PDF والصور · التشكيل التلقائي",
    free: "مجّانًا دون حساب",
    tools_title: "الأدوات",
    initiative_before: "من مشاريع",
    initiative_name: "الكتب الميسّرة",
    desk: Desk {
        help: "المساعدة",
        using: "كيف أستخدم الأداة؟",
        close: "إغلاق",
        try_example: "أو جرّب",
        example: "مثال «حلقة الفجر»",
        sample: "مثال",
        title: "حلقة الفجر",
        insert: "إدراج نص المثال",
        clear: "مسح النص",
        play: "تشغيل",
        pause: "إيقاف مؤقت",
        seek: "موضع التشغيل",
        play_from: "تشغيل من",
        play_error: "تعذّر تشغيل التسجيل.",
        next: "الجملة التالية",
        previous: "الجملة السابقة",
        lens: "اختر كلمة لتكبيرها على الصفحة",
        keys: "استخدم الأسهم لتكبير كلمة أو الانتقال بين الجمل",
        hide_marks: "إخفاء الحركات",
        show_marks: "إظهار الحركات",
        color: "تمييز الحركات",
        repeat: "إعادة كتابة الحركات",
        original: "تنزيل الأصل",
        copy: "نسخ النص",
        try_help: "كيف أجرّب المثال؟",
        save_help: "كيف أحفظ النتيجة؟",
        save: "انسخ النص أو اختر الصيغة المناسبة من أعلى النتيجة. يمكنك العودة إلى نتيجة مهمتك من رابطها قبل انتهاء صلاحيتها.",
        privacy: "متى تُحذف ملفاتي؟",
        pages: "حتى {n} صفحة",
        limit: "حتى {n} حرف",
        example_error: "تعذّر تحميل المثال. حاول مرة أخرى.",
        audio: ToolText {
            nav: "تفريغ الصوت",
            heading: "من الصوت إلى النص",
            sub: "حوّل تسجيلك إلى نصّ وملف ترجمة متزامن.",
            kind: "مثال صوتي",
            more: "عرض التفريغ كاملًا",
            usage: "اضغط على الشريط للاستماع إلى التسجيل، أو اختر موضعًا على الموجة. افتح التفريغ واضغط على توقيت أي مقطع لتشغيله.",
        },
        scan: ToolText {
            nav: "استخراج النص",
            heading: "من الصورة إلى النص",
            sub: "استخرج نصًّا من الصور وملفات PDF.",
            kind: "نص مستخرج",
            more: "مقارنة الصفحة بالنص",
            usage: "اختر كلمة في الصفحة أو النص لتكبيرها. تنقّل بين الجمل بالسهمين وافتح المقارنة للبحث في النص ومراجعة الصفحة.",
        },
        vowels: ToolText {
            nav: "تشكيل النص",
            heading: "تشكيل النص العربي",
            sub: "أضف الحركات إلى نصّ عربي أو مستند.",
            kind: "مثال للتشكيل",
            more: "قبل التشكيل وبعده",
            usage: "اضغط على القلم لإعادة كتابة الحركات. افتح المقارنة وبدّل بين النموذجين لمراجعة الفرق.",
        },
    },
    not_found_title: "الصفحة غير موجودة",
    not_found: "هذه الصفحة غير موجودة، أو انتهت صلاحيتها.",
    back_home: "العودة إلى الرئيسية",
    cancelled_user: "أُلغيت المهمة بطلبك.",
    workspace: WorkspaceText {
        reserving: "جارٍ طلب مكان في الطابور…",
        validating: "اكتمل الرفع. جارٍ التحقق من الملف…",
        observing: "جارٍ انتظار حالة المهمة…",
        delayed: "تأخرت تحديثات الحالة. يمكنك إعادة المحاولة أو فتح هذه المهمة.",
        retry_observation: "إعادة محاولة تحديث الحالة",
        recovery: "فتح هذه المهمة",
        view_result: "عرض النتيجة",
        previous_result: "النتيجة السابقة",
        previous_model: "النتيجة السابقة — {model}",
        remove_file: "إزالة الملف",
        bytes: "بايت",
        kilobytes: "كيلوبايت",
        megabytes: "ميغابايت",
        language_reload: "يؤدي تغيير اللغة إلى إعادة تحميل الصفحة. قد تفقد التعديلات غير المرسلة والمعاينة المحلية.",
        source_needed: "ألصق النص أو اختر الملف مجددًا لبدء مهمة أخرى.",
        missing: "هذه المهمة غير متاحة أو انتهت صلاحيتها. يمكنك نسخ النص المعروض هنا.",
        result: "النتيجة",
    },
    review: ReviewText {
        search_transcript: "ابحث في التفريغ",
        search_text: "ابحث في النص",
        ignore_marks: "تجاهل الحركات الشائعة",
        ignore_tatweel: "تجاهل التطويل",
        match_count: "المطابقة {current} من {total}",
        match_short: "{current}/{total}",
        no_matches: "لم يُعثر على مطابقات",
        previous_match: "المطابقة السابقة",
        next_match: "المطابقة التالية",
        clear_search: "مسح البحث",
        searching: "جارٍ البحث…",
        search_unavailable: "يحتاج البحث إلى متصفح أحدث. يمكنك تحديد النص ونسخه وتنزيله.",
        copy_all: "نسخ النص كاملًا",
        download: "تنزيل",
        copy_cue: "نسخ هذا المقطع",
        copy: "نسخ",
        copied: "نُسخ النص",
        copy_failed: "تعذّر النسخ. حدّد النص وانسخه يدويًا.",
        copy_label: "النص المراد نسخه",
        copy_close: "إغلاق لوحة النسخ",
        show_timestamps: "إظهار الأوقات",
        go_to_cue: "الانتقال إلى مقطع",
        cue_at: "المقطع {number} عند {time}",
    },
    diacritization: DiacritizationText {
        name: "تشكيل النص العربي",
        description: "أضف التشكيل إلى نص عربي أو مستند TXT أو DOCX، باستخدام شكِّلها أو CATT.",
        input_formats: "نص · TXT · DOCX",
        output_formats: "TXT · DOCX",
        input_mode: "طريقة الإدخال",
        text_mode: "نص",
        document_mode: "مستند",
        model: "النموذج",
        shakkelha: "شكِّلها",
        catt: "CATT",
        choose_model: "اختر نموذج التشكيل: شكِّلها أو CATT.",
        model_unavailable: "النموذج المختار غير متاح مؤقتًا. جرّب النموذج الآخر أو عُد لاحقًا.",
        source_label: "النص الأصلي",
        placeholder: "اكتب النص العربي أو ألصقه هنا…",
        character_count: "{count} من {max} حرف",
        text_missing: "أدخل نصًا أولًا.",
        result_label: "النص المشكول",
        submit_text: "شكِّل النص",
        submit_document: "شكِّل المستند",
        file_label: "ملف TXT أو DOCX",
        choose_file: "اختر مستندًا",
        uploading: "جارٍ رفع الملف…",
        submitting: "جارٍ إرسال النص…",
        upload_failed: "تعذّر إرسال الطلب. تحقّق من اتصالك وحاول مرة أخرى.",
        needs_javascript: "تحتاج هذه الصفحة إلى JavaScript.",
        keep_open: "أبقِ هذه الصفحة مفتوحة حتى ينتهي التشكيل، فإغلاقها يلغي المهمة.",
        reserved: "ننتظر وصول النص أو المستند…",
        running: "جارٍ التشكيل…",
        done: "اكتمل التشكيل.",
        failed: "تعذّر إكمال التشكيل. حاول مرة أخرى لاحقًا.",
        cancelled_unwatched: "أُلغي التشكيل لأن صفحته أُغلقت.",
        cancelled_shutdown: "أُلغي التشكيل أثناء تحديث الموقع. حاول مرة أخرى بعد بضع دقائق.",
        cancel: "إلغاء المهمة",
        cancelling: "جارٍ الإلغاء…",
        cancel_failed: "تعذّر تأكيد الإلغاء. حاول مرة أخرى.",
        download_text: "تنزيل النص (TXT)",
        download_docx: "تنزيل مستند Word (DOCX)",
        download_original: "تنزيل الملف الأصلي",
        another: "تشكيل نص أو مستند آخر",
        marks_note: "ستُستبدل الحركات الموجودة في النص، فراجع النتيجة.",
        closed: "نحدّث الموقع الآن. حاول مرة أخرى بعد بضع دقائق.",
        full: "الطابور ممتلئ الآن. حاول مرة أخرى بعد بضع دقائق.",
        active_job: "يوجد تشكيل قيد التنفيذ من اتصالك بالإنترنت. انتظر حتى ينتهي أو ألغِه قبل بدء طلب آخر.",
        back_to_job: "العودة إلى التشكيل",
        no_reservation: "انتهت مهلة هذا الطلب. حاول مرة أخرى.",
        missing: "اختر مستندًا أولًا.",
        wrong_type: "نقبل ملف TXT أو DOCX واحدًا فقط. ملفات DOC غير مدعومة.",
        wrong_file: "الملف {name} ليس بصيغة TXT أو DOCX.",
        invalid_utf8: "تعذّر قراءة ترميز النص. احفظ ملف TXT بترميز UTF-8 ثم حاول مرة أخرى.",
        invalid_docx: "تعذّر قراءة مستند Word. تأكد أنه ملف DOCX سليم وغير محمي بكلمة مرور.",
        unsupported_docx: "يحتوي مستند Word على عناصر لا نستطيع الحفاظ عليها أثناء التشكيل. احفظ نسخة DOCX بتنسيق أبسط أو حوّل النص إلى ملف TXT.",
        docx_limits: "يتجاوز محتوى مستند Word أو ناتج تشكيله حدود المعالجة. قسّمه إلى مستندات أصغر وفقرات أقصر ثم حاول مرة أخرى.",
        unreadable: "لم نتمكن من قراءة الملف. تأكد من سلامته وحاول مرة أخرى.",
        unavailable: "أداة التشكيل غير متاحة مؤقتًا. حاول مرة أخرى لاحقًا.",
    },
    transcription: TranscriptionText {
        model: "النموذج",
        choose_model: "اختر نموذج التفريغ: Wit.ai أو TinyASR.",
        model_unavailable: "النموذج المختار غير متاح مؤقتًا. جرّب النموذج الآخر أو عُد لاحقًا.",
        partial_unavailable: "أحد النموذجين غير متاح مؤقتًا. يمكنك استخدام النموذج المتاح الآن.",
        output_formats: "TXT · SRT",
        name: "تفريغ الصوت",
        transcript_title: "النص",
        file_label: "الملف الصوتي",
        choose_file: "اختر ملفًا صوتيًا",
        submit: "ابدأ التفريغ",
        uploading: "جارٍ رفع الملف…",
        upload_failed: "تعذّر رفع الملف. تحقّق من اتصالك وحاول مرة أخرى.",
        needs_javascript: "تحتاج هذه الصفحة إلى JavaScript.",
        keep_open: "أبقِ هذه الصفحة مفتوحة حتى ينتهي التفريغ، فإغلاقها يلغيه.",
        reserved: "ننتظر وصول الملف…",
        running: "جارٍ التفريغ…",
        done: "اكتمل التفريغ.",
        partial: "التفريغ جزئي. حدّدنا أوقات المقاطع التي تعذّر تفريغها في النص وملفات التنزيل.",
        partial_text: "تنزيل النص الجزئي (TXT)",
        partial_srt: "تنزيل الترجمة الجزئية (SRT)",
        damaged: "تعذّرت قراءة التسجيل بالكامل. أعد تصديره من المصدر بصيغة MP3 أو M4A وارفعه مرة أخرى.",
        download_text: "تنزيل النص (TXT)",
        download_srt: "تنزيل الترجمة (SRT)",
        no_speech: "لم نجد كلامًا في هذا التسجيل.",
        failed: "تعذّر إكمال التفريغ. حاول مرة أخرى لاحقًا.",
        cancelled_unwatched: "أُلغي التفريغ لأن صفحته أُغلقت.",
        cancelled_shutdown: "أُلغي التفريغ أثناء تحديث الموقع. ارفع الملف مرة أخرى بعد بضع دقائق.",
        another: "تفريغ ملف آخر",
        closed: "نحدّث الموقع الآن. حاول مرة أخرى بعد بضع دقائق.",
        full: "الطابور ممتلئ الآن. حاول مرة أخرى بعد بضع دقائق.",
        active_job: "يوجد تفريغ قيد التنفيذ من اتصالك بالإنترنت. انتظر حتى ينتهي، ثم ارفع ملفًا آخر.",
        back_to_job: "العودة إلى تفريغك",
        no_reservation: "انتهت مهلة هذا الرفع. حاول مرة أخرى.",
        missing: "اختر ملفًا صوتيًا أولًا.",
        wrong_type: "نقبل ملفات MP3 وM4A فقط.",
        wrong_file: "الملف {name} ليس بصيغة MP3 أو M4A.",
        unreadable: "لم نتمكن من قراءة الملف تسجيلًا صوتيًا بصيغة MP3 أو M4A.",
    },
    ocr: OcrText {
        review: OcrReviewText {
            source_title: "المستند الأصلي",
            text_title: "النص المستخرج",
            view_label: "طريقة العرض",
            source_view: "الأصل",
            text_view: "النص",
            previous_page: "الصفحة السابقة",
            next_page: "الصفحة التالية",
            page_label: "رقم الصفحة",
            page_of: "من",
            page_position: "الصفحة {current} من {total}",
            page_name: "الصفحة {current}",
            page_error: "أدخل رقم صفحة صحيحًا من 1 إلى {total}.",
            fit_width: "ملاءمة العرض",
            fit_page: "ملاءمة الصفحة",
            zoom_in: "تكبير",
            zoom_out: "تصغير",
            zoom_label: "تكبير الأصل",
            copy_page: "نسخ هذه الصفحة",
            source_missing: "اختر الملف الأصلي لاستعادة المعاينة. لن تُعاد عملية استخراج النص.",
            source_confirm: "أؤكد أن هذا هو الملف الأصلي",
            source_file: "ملف PDF أو الصورة الأصلية",
            source_attach: "استعادة المعاينة",
            source_local: "أصل مرفق محليًا",
            source_browser: "الأصل متاح في هذا المتصفح فقط",
            source_loading: "جارٍ تحميل المعاينة المحلية…",
            source_failed: "تعذّر عرض المعاينة المحلية. اختر الملف الأصلي مجددًا للمحاولة. لا يزال النص المستخرج والتنزيلات متاحين.",
            source_mismatch: "عدد صفحات هذا الملف {actual}، وعدد صفحات النتيجة {total}. اختر الملف الأصلي.",
            source_required: "اختر الملف الأصلي وأكّد ذلك قبل استعادة المعاينة.",
            all_blank: "لم نجد نصًا في هذا المستند. يمكنك مراجعة صفحاته.",
        },
        name: "استخراج النص من الصور",
        description: "حوّل ملفات PDF وصور JPG وPNG إلى نص قابل للتحرير باستخدام Google Drive أو ورقة، ونزّله بصيغ TXT وDOCX وJSON.",
        output_formats: "TXT · DOCX · JSON",
        model: "النموذج",
        drive: "Google Drive",
        waraqa: "ورقة",
        choose_model: "اختر نموذج استخراج النص: Google Drive أو ورقة.",
        model_unavailable: "النموذج المختار غير متاح مؤقتًا. جرّب النموذج الآخر أو عُد لاحقًا.",
        partial_unavailable: "أحد النماذج غير متاح مؤقتًا. يمكنك استخدام النموذج المتاح الآن.",
        preview_title: "النص صفحةً صفحة",
        file_label: "ملف PDF أو صورة",
        choose_file: "اختر ملف PDF أو صورة",
        submit: "ابدأ استخراج النص",
        uploading: "جارٍ رفع الملف…",
        upload_failed: "تعذّر رفع الملف. تحقّق من اتصالك وحاول مرة أخرى.",
        needs_javascript: "تحتاج هذه الصفحة إلى JavaScript.",
        keep_open: "أبقِ هذه الصفحة مفتوحة حتى ينتهي استخراج النص، فإغلاقها يلغيه.",
        reserved: "ننتظر وصول الملف…",
        running: "جارٍ استخراج النص…",
        done: "اكتمل استخراج النص.",
        download_text: "تنزيل النص (TXT)",
        download_docx: "تنزيل مستند Word (DOCX)",
        download_json: "تنزيل بيانات الصفحات (JSON)",
        no_text: "لم نجد نصًا في هذه الصفحة.",
        failed: "تعذّر إكمال استخراج النص. حاول مرة أخرى لاحقًا.",
        cancelled_unwatched: "أُلغي استخراج النص لأن صفحته أُغلقت.",
        cancelled_shutdown: "أُلغي استخراج النص أثناء تحديث الموقع. ارفع الملف مرة أخرى بعد بضع دقائق.",
        another: "استخراج النص من ملف آخر",
        closed: "نحدّث الموقع الآن. حاول مرة أخرى بعد بضع دقائق.",
        full: "الطابور ممتلئ الآن. حاول مرة أخرى بعد بضع دقائق.",
        active_job: "يوجد استخراج نص قيد التنفيذ من اتصالك بالإنترنت. انتظر حتى ينتهي، ثم ارفع ملفًا آخر.",
        back_to_job: "العودة إلى ملفك",
        no_reservation: "انتهت مهلة هذا الرفع. حاول مرة أخرى.",
        missing: "اختر ملف PDF أو صورة أولًا.",
        wrong_type: "نقبل ملف PDF واحدًا أو صورة JPG أو PNG واحدة فقط.",
        wrong_file: "الملف {name} ليس بصيغة PDF أو JPG أو PNG.",
        unreadable: "لم نتمكن من قراءة الملف. تأكد من سلامته وأنه غير محمي بكلمة مرور.",
        unavailable: "أداة استخراج النص غير متاحة مؤقتًا. حاول مرة أخرى لاحقًا.",
    },
};

// Preserve the requested Arabic model spelling and its combining-mark order.
#[allow(clippy::unicode_not_nfc)]
static EN: Text = Text {
    all_tools: "All tools",
    name: "English",
    site_name: "arabi.tools",
    home_label: "Homepage",
    skip_to_main: "Skip to main content",
    tagline: "Free tools for the Arabic language",
    description: "Free tools for audio transcription, extracting text from PDFs and images, and Arabic diacritization, with no account and nothing to install.",
    preview_alt: "The arabi.tools logo above the words: Free tools for the Arabic language. Audio transcription · PDF/image text recognition · Automatic diacritization",
    free: "Free, no account required",
    tools_title: "Tools",
    initiative_before: "A project by",
    initiative_name: "iEasyBooks",
    desk: Desk {
        help: "Help",
        using: "Using this tool",
        close: "Close",
        try_example: "or try",
        example: "the Fajr circle sample",
        sample: "Sample",
        title: "The Fajr circle",
        insert: "Insert sample",
        clear: "Clear text",
        play: "Play",
        pause: "Pause",
        seek: "Playback position",
        play_from: "Play at",
        play_error: "Unable to play the recording.",
        next: "Next sentence",
        previous: "Previous sentence",
        lens: "Choose a word to magnify it",
        keys: "Use arrow keys to magnify words or change sentences",
        hide_marks: "Hide marks",
        show_marks: "Show marks",
        color: "Highlight marks",
        repeat: "Replay the pen",
        original: "Download original",
        copy: "Copy text",
        try_help: "How do I try the sample?",
        save_help: "How do I save the result?",
        save: "Copy the text or select a format above the result. You can revisit a job using its link until it expires.",
        privacy: "When are files deleted?",
        pages: "Up to {n} pages",
        limit: "Up to {n} characters",
        example_error: "Could not load the sample. Try again.",
        audio: ToolText {
            nav: "Transcribe",
            heading: "Audio transcription",
            sub: "Get a transcript and timed subtitles.",
            kind: "Audio sample",
            more: "Full transcript",
            usage: "Tap the cassette to listen or seek on the waveform. Open the transcript and choose a timestamp to play that segment.",
        },
        scan: ToolText {
            nav: "Extract text",
            heading: "Text from images",
            sub: "Extract text from images and PDFs.",
            kind: "Extracted text",
            more: "Compare text",
            usage: "Select a word to magnify it. Use the arrows to change sentences. Open the comparison to search and check the page.",
        },
        vowels: ToolText {
            nav: "Diacritize",
            heading: "Arabic diacritics",
            sub: "Add vowel marks to Arabic text or files.",
            kind: "Sample",
            more: "Compare texts",
            usage: "Tap the pen to replay the marks. Open the comparison and switch between models to compare their readings.",
        },
    },
    not_found_title: "Page not found",
    not_found: "This page doesn't exist, or it has expired.",
    back_home: "Back to home",
    cancelled_user: "You cancelled this job.",
    workspace: WorkspaceText {
        reserving: "Requesting a place in the queue…",
        validating: "Upload complete. Checking the file…",
        observing: "Waiting for job status…",
        delayed: "Status updates are delayed. You can retry or open this job.",
        retry_observation: "Retry status updates",
        recovery: "Open this job",
        view_result: "View result",
        previous_result: "Previous result",
        previous_model: "Previous result — {model}",
        remove_file: "Remove file",
        bytes: "bytes",
        kilobytes: "KB",
        megabytes: "MB",
        language_reload: "Changing language reloads this page. Unsent changes and the local preview may be lost.",
        source_needed: "Paste your text or select your file again to start another job.",
        missing: "This job is unavailable or has expired. Text already shown here can still be copied.",
        result: "Result",
    },
    review: ReviewText {
        search_transcript: "Search transcript",
        search_text: "Search text",
        ignore_marks: "Ignore common diacritics",
        ignore_tatweel: "Ignore tatweel",
        match_count: "Match {current} of {total}",
        match_short: "{current}/{total}",
        no_matches: "No matches found",
        previous_match: "Previous match",
        next_match: "Next match",
        clear_search: "Clear search",
        searching: "Searching…",
        search_unavailable: "Search needs a newer browser. You can still select, copy, and download the text.",
        copy_all: "Copy all text",
        download: "Download",
        copy_cue: "Copy this cue",
        copy: "Copy",
        copied: "Text copied",
        copy_failed: "Copying was unavailable. Select the text and copy it manually.",
        copy_label: "Text to copy",
        copy_close: "Close copy panel",
        show_timestamps: "Show timestamps",
        go_to_cue: "Go to cue",
        cue_at: "Cue {number} at {time}",
    },
    diacritization: DiacritizationText {
        name: "Arabic diacritization",
        description: "Add diacritics to Arabic text or a TXT or DOCX document using شكِّلها or CATT.",
        input_formats: "Text · TXT · DOCX",
        output_formats: "TXT · DOCX",
        input_mode: "Input method",
        text_mode: "Text",
        document_mode: "Document",
        model: "Model",
        shakkelha: "شكِّلها",
        catt: "CATT",
        choose_model: "Choose a diacritization model: شكِّلها or CATT.",
        model_unavailable: "The selected model is temporarily unavailable. Try the other model or return later.",
        source_label: "Original text",
        placeholder: "Type or paste Arabic text here…",
        character_count: "{count} / {max} characters",
        text_missing: "Enter some text first.",
        result_label: "Diacritized text",
        submit_text: "Diacritize text",
        submit_document: "Diacritize document",
        file_label: "TXT or DOCX file",
        choose_file: "Choose a document",
        uploading: "Uploading…",
        submitting: "Sending text…",
        upload_failed: "The request failed. Check your connection and try again.",
        needs_javascript: "This page needs JavaScript.",
        keep_open: "Keep this page open until diacritization finishes. Closing it cancels the job.",
        reserved: "Waiting for your text or document…",
        running: "Adding diacritics…",
        done: "Diacritization complete.",
        failed: "Diacritization could not be completed. Please try again later.",
        cancelled_unwatched: "Diacritization was cancelled because its page was closed.",
        cancelled_shutdown: "Diacritization was cancelled while we updated the site. Please try again in a few minutes.",
        cancel: "Cancel job",
        cancelling: "Cancelling…",
        cancel_failed: "We could not confirm cancellation. Please try again.",
        download_text: "Download text (.txt)",
        download_docx: "Download Word document (.docx)",
        download_original: "Download original file",
        another: "Diacritize another text or document",
        marks_note: "Existing diacritics are replaced; review the result.",
        closed: "We are updating the site. Please try again in a few minutes.",
        full: "The queue is full right now. Please try again in a few minutes.",
        active_job: "Diacritization from your connection is already in progress. Wait for it to finish or cancel it before starting another request.",
        back_to_job: "Back to your diacritization",
        no_reservation: "This request expired. Please try again.",
        missing: "Choose a document first.",
        wrong_type: "Choose exactly one TXT or DOCX file. DOC files are not supported.",
        wrong_file: "{name} is not a TXT or DOCX file.",
        invalid_utf8: "We could not read the text encoding. Save the TXT file as UTF-8 and try again.",
        invalid_docx: "We could not read this Word document. Check that it is a valid DOCX file and is not password protected.",
        unsupported_docx: "This Word document contains content we cannot preserve during diacritization. Save a simpler DOCX copy or convert the text to TXT.",
        docx_limits: "This Word document's content or diacritized output exceeds processing limits. Split it into smaller documents and shorter paragraphs, then try again.",
        unreadable: "We could not read this file. Check that it is valid and try again.",
        unavailable: "Arabic diacritization is temporarily unavailable. Please try again later.",
    },
    transcription: TranscriptionText {
        model: "Model",
        choose_model: "Choose a transcription model: Wit.ai or TinyASR.",
        model_unavailable: "The selected model is temporarily unavailable. Try the other model or return later.",
        partial_unavailable: "One model is temporarily unavailable. You can use the available model now.",
        output_formats: "TXT · SRT",
        name: "Audio transcription",
        transcript_title: "Transcript",
        file_label: "Audio file",
        choose_file: "Choose an audio file",
        submit: "Start transcription",
        uploading: "Uploading…",
        upload_failed: "The upload failed. Check your connection and try again.",
        needs_javascript: "This page needs JavaScript.",
        keep_open: "Keep this page open until the transcription is done. Closing it cancels it.",
        reserved: "Waiting for your file…",
        running: "Transcribing…",
        done: "Transcription complete.",
        partial: "Partial transcript. Missing sections are marked with timestamps in the transcript and downloads.",
        partial_text: "Download partial text (.txt)",
        partial_srt: "Download partial subtitles (.srt)",
        damaged: "We couldn't read the entire recording. Export it again from the original source as MP3 or M4A and upload the new file.",
        download_text: "Download text (.txt)",
        download_srt: "Download subtitles (.srt)",
        no_speech: "We didn't find any speech in this recording.",
        failed: "The transcription couldn't be completed. Please try again later.",
        cancelled_unwatched: "The transcription was cancelled because its page was closed.",
        cancelled_shutdown: "The transcription was cancelled while we updated the site. Please upload the file again in a few minutes.",
        another: "Transcribe another file",
        closed: "We're updating the site. Please try again in a few minutes.",
        full: "The queue is full right now. Please try again in a few minutes.",
        active_job: "A transcription from your connection is already in progress. Wait for it to finish, then upload another file.",
        back_to_job: "Back to your transcription",
        no_reservation: "This upload expired. Please try again.",
        missing: "Choose an audio file first.",
        wrong_type: "Only MP3 and M4A files are accepted.",
        wrong_file: "{name} is not an MP3 or M4A file.",
        unreadable: "We couldn't read this file as MP3 or M4A audio.",
    },
    ocr: OcrText {
        review: OcrReviewText {
            source_title: "Original document",
            text_title: "Recognized text",
            view_label: "Review view",
            source_view: "Original",
            text_view: "Text",
            previous_page: "Previous page",
            next_page: "Next page",
            page_label: "Page number",
            page_of: "of",
            page_position: "Page {current} of {total}",
            page_name: "Page {current}",
            page_error: "Enter a whole page number from 1 to {total}.",
            fit_width: "Fit to width",
            fit_page: "Fit page",
            zoom_in: "Zoom in",
            zoom_out: "Zoom out",
            zoom_label: "Source zoom",
            copy_page: "Copy this page",
            source_missing: "Select the original file to restore the preview. Recognition will not run again.",
            source_confirm: "I confirm this is the original file",
            source_file: "Original PDF or image",
            source_attach: "Restore preview",
            source_local: "Locally attached source",
            source_browser: "Source available in this browser only",
            source_loading: "Loading local preview…",
            source_failed: "The local preview could not be displayed. Select the original file again to retry. Your recognized text and downloads are still available.",
            source_mismatch: "This file has {actual} pages; the result has {total}. Select the original file.",
            source_required: "Select the original file and confirm it before restoring the preview.",
            all_blank: "No text was found in this document. You can still review its pages.",
        },
        name: "Text recognition (OCR)",
        description: "Turn PDFs and JPG or PNG images into editable text using Google Drive or Waraqa, with TXT, DOCX and JSON downloads.",
        output_formats: "TXT · DOCX · JSON",
        model: "Model",
        drive: "Google Drive",
        waraqa: "Waraqa",
        choose_model: "Choose an OCR model: Google Drive or Waraqa.",
        model_unavailable: "The selected model is temporarily unavailable. Try the other model or return later.",
        partial_unavailable: "One model is temporarily unavailable. You can use the available model now.",
        preview_title: "Text by page",
        file_label: "PDF or image file",
        choose_file: "Choose a PDF or image",
        submit: "Extract text",
        uploading: "Uploading…",
        upload_failed: "The upload failed. Check your connection and try again.",
        needs_javascript: "This page needs JavaScript.",
        keep_open: "Keep this page open until text recognition finishes. Closing it cancels the job.",
        reserved: "Waiting for your file…",
        running: "Recognizing text…",
        done: "Text recognition complete.",
        download_text: "Download text (.txt)",
        download_docx: "Download Word document (.docx)",
        download_json: "Download pages (.json)",
        no_text: "No text was found on this page.",
        failed: "Text recognition could not be completed. Please try again later.",
        cancelled_unwatched: "Text recognition was cancelled because its page was closed.",
        cancelled_shutdown: "Text recognition was cancelled while we updated the site. Please upload the file again in a few minutes.",
        another: "Recognize another file",
        closed: "We are updating the site. Please try again in a few minutes.",
        full: "The queue is full right now. Please try again in a few minutes.",
        active_job: "Text recognition from your connection is already in progress. Wait for it to finish, then upload another file.",
        back_to_job: "Back to your document",
        no_reservation: "This upload expired. Please try again.",
        missing: "Choose a PDF or image first.",
        wrong_type: "Choose exactly one PDF, JPG or PNG file.",
        wrong_file: "{name} is not a PDF, JPG or PNG file.",
        unreadable: "We could not read this file. Check that it is valid and is not password protected.",
        unavailable: "Text recognition is temporarily unavailable. Please try again later.",
    },
};
