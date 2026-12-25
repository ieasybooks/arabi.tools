//! Shared browser workspace controls. Tool shards retain their own queue contracts.

use std::time::Duration;

use topcoat::{
    Result,
    asset::{Asset, asset},
    context::Cx,
    icon::{IconData, icon},
    router::{
        StatusCode,
        error::not_found,
        header::{CACHE_CONTROL, HeaderValue},
        response::response_headers,
    },
    runtime::{Event, Signal, connected},
    view::{BoxView, View, ViewExt, component, emit, live, view},
};

use crate::{
    i18n::Locale,
    icons,
    queue::{JobId, Queue, Rejection, Status, Watch},
};

pub(crate) const SCRIPT: Asset = asset!("./app/workspace.js");
const UPLOAD_SCRIPT: Asset = asset!("./app/upload.js");

/// Load the mounting registry before the controllers on both direct and live results.
#[component]
pub(crate) async fn review_scripts(cx: &Cx, review: Asset, upload: bool) -> Result<impl View> {
    Ok(view! {
        <script src=(SCRIPT) defer=(true)></script>
        if upload {
            <script src=(UPLOAD_SCRIPT) defer=(true)></script>
        }
        <script src=(crate::result_controls::COPY_SCRIPT) defer=(true)></script>
        <script src=(crate::result_controls::SEARCH_SCRIPT) defer=(true)></script>
        <script src=(review) defer=(true)></script>
    })
}

pub(crate) fn private_response(cx: &Cx) {
    response_headers(cx).append(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
}

pub(crate) fn rejection_status(rejection: Rejection) -> StatusCode {
    match rejection {
        Rejection::Closed | Rejection::Full => StatusCode::SERVICE_UNAVAILABLE,
        Rejection::ActiveJob => StatusCode::TOO_MANY_REQUESTS,
        Rejection::NoReservation => StatusCode::CONFLICT,
    }
}

/// Browser phase and visual state for jobs without a user cancellation control.
pub(crate) fn job_state<R>(status: &Status<R>) -> (&'static str, &'static str, Option<IconData>) {
    match status {
        Status::Reserved => ("reserved", "waiting", Some(icons::WAITING)),
        Status::Waiting { .. } => ("queued", "waiting", Some(icons::WAITING)),
        Status::Running { .. } => ("processing", "running", None),
        Status::Done(_) => ("completed", "done", Some(icons::DONE)),
        Status::Failed | Status::Cancelled(_) => ("failed", "failed", Some(icons::FAILED)),
    }
}

/// Keep idle connections open and refresh the browser's observation deadline.
const HEARTBEAT: Duration = Duration::from_secs(30);

/// The workspace starts with an empty job signal and clears it after each terminal update.
pub(crate) fn observe<'a, R: Send + Sync + 'static, V: View + 'a>(
    cx: &'a Cx,
    job: &str,
    queue: &Queue<R>,
    render: impl Fn(JobId, Status<R>) -> V + Send + 'a,
) -> Result<BoxView<'a>> {
    private_response(cx);
    if job.is_empty() {
        return Ok(().boxed());
    }
    let id = job.parse::<JobId>().map_err(|_| not_found())?;
    let watch = queue.watch(&id);
    Ok(live_job(cx, id, watch, render))
}

/// Render a job until it finishes or disappears. An upload that never reaches
/// submission can lose its reservation before or after the first emission.
pub(crate) fn live_job<'a, R: Send + Sync + 'static, V: View + 'a>(
    cx: &'a Cx,
    id: JobId,
    watch: Option<Watch<R>>,
    render: impl Fn(JobId, Status<R>) -> V + Send + 'a,
) -> BoxView<'a> {
    live! {
        if let Some(mut watch) = watch {
            loop {
                let status = watch.status();
                let finished = status.is_finished();
                let token = emit! { (render(id.clone(), status).boxed()) }?;
                if finished || !connected(cx) {
                    drop(watch);
                    return Ok(token);
                }
                tokio::select! {
                    changed = watch.changed() => if !changed { break; },
                    () = tokio::time::sleep(HEARTBEAT) => {}
                }
            }
        }
        emit! {
            <div data-job-id=(id.to_string()) data-phase="missing">
                <p class="status">(Locale::of(cx).text().workspace.missing)</p>
            </div>
        }
    }
    .boxed()
}

/// A documented DOM event updates the signal; the bound acknowledgement lets a
/// controller retry an event sent before Topcoat has hydrated the page.
#[component]
pub(crate) async fn bridge(cx: &Cx, job: Signal<String>) -> Result<impl View> {
    Ok(view! {
        <input
            type="hidden"
            class="workspace-bridge"
            :data-ack=$(job.get())
            @input=$(|event: Event| job.set(event.target.value))
        >
    })
}

/// A kind of file a tool accepts, which picks the chosen file's icon by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    Audio,
    Document,
    Image,
}

impl FileKind {
    fn icon(self) -> IconData {
        match self {
            Self::Audio => icons::AUDIO,
            Self::Document => icons::DOCUMENT,
            Self::Image => icons::IMAGE,
        }
    }

    fn extensions(self) -> &'static str {
        match self {
            Self::Audio => "mp3,m4a",
            Self::Document => "pdf,docx,txt",
            Self::Image => "jpg,jpeg,png",
        }
    }
}

/// The chosen file, which takes the drop zone's place like an attachment: an icon for its
/// kind, its name with its size and type under it, then Remove. The invisible file input still
/// covers the row, so clicking it chooses another file. The script fills it in and shows only
/// the icon for the file's kind; it stays hidden until a file is chosen.
#[component]
pub(crate) async fn file_row(
    cx: &Cx,
    locale: crate::i18n::Locale,
    kinds: &'static [FileKind],
) -> Result<impl View> {
    let text = &locale.text().workspace;
    Ok(view! {
        <div class="file-row">
            for kind in kinds {
                <span class="file-icon" data-extensions=(kind.extensions())>
                    icon(data: kind.icon(), size: 20)
                </span>
            }
            <span class="file-details">
                <span class="file-name" dir="auto"></span>
                <span class="file-size" dir="auto"></span>
            </span>
            <button
                type="button"
                class="icon-button remove-file"
                aria-label=(text.remove_file)
                title=(text.remove_file)
            >
                icon(data: icons::CLEAR, size: 16)
            </button>
        </div>
    })
}

pub(crate) struct UploadModel {
    pub value: &'static str,
    pub name: &'static str,
    pub name_locale: Locale,
    pub detail: String,
    pub limits: String,
    pub too_large: String,
    pub privacy: String,
    pub available: bool,
}

#[component]
pub(crate) async fn model_choice(
    cx: &Cx,
    locale: Locale,
    models: Vec<UploadModel>,
    selected: &'static str,
) -> Result<impl View> {
    let label = locale.text().workspace.model;
    Ok(view! {
        <fieldset class="model-choice" hidden=(models.len() == 1)>
            <legend class="visually-hidden">(label)</legend>
            <span class="model-choice-label" aria-hidden="true">(label)</span>
            for model in models {
                <label>
                    <input
                        type="radio"
                        name="model"
                        value=(model.value)
                        aria-label=(model.name)
                        aria-describedby=(format!("model-limit-{}", model.value))
                        data-limits=(model.limits)
                        data-too-large=(model.too_large)
                        data-privacy=(model.privacy)
                        checked=(model.value == selected)
                        disabled=(!model.available)
                    >
                    <span class="model-info">
                        <bdi
                            lang=(model.name_locale.code())
                            dir=(model.name_locale.dir())
                        >
                            (model.name)
                        </bdi>
                        <small id=(format!("model-limit-{}", model.value))>
                            (model.detail)
                        </small>
                    </span>
                </label>
            }
        </fieldset>
    })
}

/// The page's one muted line, with its lock, on what happens to the visitor's files and results:
/// under the input until there is a result, then at the foot of the result.
#[component]
pub(crate) async fn privacy_note(cx: &Cx, text: String) -> Result<impl View> {
    Ok(view! {
        <p class="privacy-note">
            icon(data: icons::LOCK, size: 16)
            <span>(text)</span>
        </p>
    })
}

/// Shown under progress: a keep-open warning and the job's own page while it runs,
/// and a jump to its finished result that appears on keyboard focus, like a skip link.
#[component]
pub(crate) async fn progress_links(
    cx: &Cx,
    locale: crate::i18n::Locale,
    keep_open: &'static str,
) -> Result<impl View> {
    let text = &locale.text().workspace;
    Ok(view! {
        <p class="keep-open" hidden=(true)>
            icon(data: icons::WARNING, size: 20)
            <span>(keep_open)</span>
        </p>
        <p class="progress-links">
            <a class="view-result" href="#workspace-result" hidden=(true)>
                (text.view_result)
            </a>
            <a class="workspace-recovery" hidden=(true)>(text.recovery)</a>
        </p>
    })
}

/// The live reader and retry controls appear here as a job progresses.
#[component]
pub(crate) async fn review(cx: &Cx, locale: crate::i18n::Locale) -> Result<impl View> {
    let text = &locale.text().workspace;
    Ok(view! {
        <section class="workspace-review">
            <div class="observation-notice">
                <p class="observation-status" role="status" hidden=(true)>
                    (text.delayed)
                </p>
                <button
                    type="button"
                    class="button secondary compact retry-observation"
                    hidden=(true)
                >
                    (text.retry_observation)
                </button>
            </div>
            <p class="previous-result" hidden=(true)></p>
            <div
                id="workspace-result"
                class="workspace-result"
                tabindex="-1"
                aria-label=(text.result)
            ></div>
        </section>
    })
}
