//! The transcription tool's upload page.

mod jobs;
use crate::studio::{self, Tool};

use topcoat::{
    Result,
    asset::{Asset, asset},
    context::{Cx, context},
    icon::icon,
    router::{href, page, request::client_ip},
    runtime::signal,
    view::{View, component, view},
};

use crate::i18n::Locale;
use crate::icons;
use crate::meta::PageMeta;
use crate::queue::Rejection;
use crate::tools::transcription::{EXTENSIONS, MAX_UPLOAD_BYTES, Transcription};
use crate::workspace::FileKind;

pub(super) const REVIEW_SCRIPT: Asset = asset!("./transcript.js");

/// The kinds of file this tool accepts, for the chosen file's icon.
const KINDS: &[FileKind] = &[FileKind::Audio];

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    Ok(view! { workspace() })
}

#[component]
pub(super) async fn workspace(cx: &Cx) -> Result<impl View> {
    let locale = Locale::of(cx);
    let text = &locale.text().transcription;
    let transcription = context::<Transcription>(cx);
    Ok(view! {
        <section class="workspace">
            <div class="container workspace-layout work transcribe">
                <div class="workspace-entry">
                    studio::heading(locale: locale, tool: Tool::Audio)
                    match transcription.queue.availability(client_ip(cx)) {
                        Err(rejection) => {
                            <div class="workspace-card">
                                <div class="notice">
                                    icon(data: icons::WARNING, size: 20)
                                    <div class="notice-body">
                                        <p>(locale.rejection(rejection))</p>
                                        if rejection == Rejection::ActiveJob {
                                            if let Some(job) = jobs::unfinished_job(cx) {
                                                <p><a href=(job)>(text.back_to_job)</a></p>
                                            }
                                        }
                                    </div>
                                </div>
                            </div>
                        }
                        Ok(()) => {
                            upload_form(locale: locale)
                        }
                    }
                </div>
                studio::card(locale: locale, tool: Tool::Audio)
            </div>
        </section>
        crate::workspace::review_scripts(review: REVIEW_SCRIPT, upload: true)
    })
}

/// This input stays mounted while the shard observes only the accepted job.
#[component]
async fn upload_form(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = &locale.text().transcription;
    let workspace = &locale.text().workspace;
    let job = signal(cx, String::new);
    Ok(view! {
        <div data-workspace="transcript" data-previous=(workspace.previous_result)>
            <form
                id="upload-form"
                class="upload workspace-input"
                method="post"
                action=(href!(page))
                novalidate=(true)
                data-tool="transcribe"
                data-reserve=(href!(jobs::reserve))
                data-extensions=(EXTENSIONS.join(","))
                data-max-bytes=(MAX_UPLOAD_BYTES)
                data-missing=(text.missing)
                data-wrong-type=(text.wrong_type)
                data-wrong-file=(text.wrong_file)
                data-too-large=(locale.audio_too_large())
                data-failed=(text.upload_failed)
                data-uploading=(text.uploading)
                data-reserving=(workspace.reserving)
                data-validating=(workspace.validating)
                data-observing=(workspace.observing)
                data-bytes=(workspace.bytes)
                data-kilobytes=(workspace.kilobytes)
                data-megabytes=(workspace.megabytes)
            >
                <div class="dropzone">
                    <input
                        id="audio"
                        type="file"
                        name="file"
                        accept=".mp3,.m4a,audio/mpeg,audio/mp4,audio/x-m4a"
                        aria-label=(text.file_label)
                        aria-describedby="upload-error"
                    >
                    studio::picker(locale: locale, tool: Tool::Audio)
                    <p class="dropzone-hint">(locale.upload_limits())</p>
                    crate::workspace::file_row(locale: locale, kinds: KINDS)
                </div>
                <p id="upload-error" class="error" role="alert" hidden=(true)></p>
                <a class="return-to-job" hidden=(true)>(text.back_to_job)</a>
                <div class="form-actions">
                    <button type="submit" class="button primary" disabled=(true)>
                        (text.submit)
                    </button>
                </div>
                <div class="upload-progress" hidden=(true)>
                    <progress max="100" aria-label=(text.uploading)></progress>
                    <p id="job-status" class="submission-status" role="status"></p>
                    <p class="submission-percent" dir="ltr"></p>
                    <p class="server-detail hint"></p>
                    crate::workspace::progress_links(
                        locale: locale,
                        keep_open: text.keep_open
                    )
                </div>
            </form>
            crate::workspace::privacy_note(text: locale.privacy_note())
            crate::workspace::bridge(job: job.clone())
            <div class="workspace-observer" hidden=(true)>
                jobs::job::observe(job: $(job.get()))
            </div>
            crate::workspace::review(locale: locale)
        </div>
        <noscript><p class="notice">(text.needs_javascript)</p></noscript>
    })
}

/// What the tool's pages tell search engines and link previews: the upload page is indexed and
/// described as a free web app; job pages are private. `None` for other paths.
pub(crate) fn meta(cx: &Cx, locale: Locale, origin: &str) -> Option<PageMeta> {
    PageMeta::tool(
        cx,
        locale,
        origin,
        &href!(page).resolve(cx),
        locale.text().transcription.name,
        locale.transcription_summary(),
        "MultimediaApplication",
    )
}

#[page("./sample")]
pub(crate) async fn sample(cx: &Cx) -> Result<impl View> {
    let locale = Locale::of(cx);
    Ok(view! {
        <section class="container sample-result">
            jobs::job::example(locale: locale)
            <div class="sample-links">
                <a href=(href!(page))>
                    <span class="forward">icon(data: icons::BACK, size: 18)</span>
                    (Tool::Audio.labels(locale).nav)
                </a>
                <a href=(studio::RECORDING) download="fajr.mp3">
                    icon(data: icons::DOWNLOAD, size: 18)
                    (locale.text().desk.original)
                </a>
            </div>
        </section>
        crate::workspace::review_scripts(review: REVIEW_SCRIPT, upload: false)
    })
}
