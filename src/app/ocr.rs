//! The OCR tool's upload page.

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
use crate::tools::ocr::{EXTENSIONS, Engine, MAX_UPLOAD_BYTES, Ocr};
use crate::workspace::FileKind;

pub(super) const REVIEW_SCRIPT: Asset = asset!("./ocr-review.js");

/// The kinds of file this tool accepts, for the chosen file's icon.
const KINDS: &[FileKind] = &[FileKind::Document, FileKind::Image];

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    let locale = Locale::of(cx);
    let text = &locale.text().ocr;
    let ocr = context::<Ocr>(cx);
    Ok(view! {
        <section class="workspace">
            <div class="container workspace-layout work ocr">
                <div class="workspace-entry">
                    studio::heading(locale: locale, tool: Tool::Scan)
                    if let Some(default_engine) = ocr.default_engine() {
                        match ocr.queue.availability(client_ip(cx)) {
                            Err(rejection) => {
                                <div class="workspace-card">
                                    <div class="notice">
                                        icon(data: icons::WARNING, size: 20)
                                        <div class="notice-body">
                                            <p>(locale.ocr_rejection(rejection))</p>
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
                                upload_form(locale: locale, default_engine: default_engine)
                            }
                        }
                    } else {
                        <div class="workspace-card">
                            <p class="notice" role="status">(text.unavailable)</p>
                        </div>
                    }
                </div>
                studio::card(locale: locale, tool: Tool::Scan)
            </div>
        </section>
        crate::workspace::review_scripts(review: REVIEW_SCRIPT, upload: true)
    })
}

/// This input stays mounted while the shard observes only the accepted job.
#[component]
async fn upload_form(cx: &Cx, locale: Locale, default_engine: Engine) -> Result<impl View> {
    let text = &locale.text().ocr;
    let workspace = &locale.text().workspace;
    let ocr = context::<Ocr>(cx);
    let all_available = Engine::ALL
        .into_iter()
        .all(|engine| ocr.engine_available(engine));
    let job = signal(cx, String::new);
    Ok(view! {
        <div
            data-workspace="ocr"
            data-previous=(workspace.previous_result)
            data-previous-model=(workspace.previous_model)
        >
            <form
                id="upload-form"
                class="upload workspace-input"
                method="post"
                action=(href!(page))
                novalidate=(true)
                data-tool="ocr"
                data-reserve=(href!(jobs::reserve))
                data-extensions=(EXTENSIONS.join(","))
                data-max-bytes=(MAX_UPLOAD_BYTES)
                data-missing=(text.missing)
                data-wrong-type=(text.wrong_type)
                data-wrong-file=(text.wrong_file)
                data-too-large=(locale.too_large())
                data-failed=(text.upload_failed)
                data-model-unavailable=(text.model_unavailable)
                data-uploading=(text.uploading)
                data-reserving=(workspace.reserving)
                data-validating=(workspace.validating)
                data-observing=(workspace.observing)
                data-bytes=(workspace.bytes)
                data-kilobytes=(workspace.kilobytes)
                data-megabytes=(workspace.megabytes)
            >
                model_choice(locale: locale, selected: default_engine)
                <div class="dropzone">
                    <input
                        id="document"
                        type="file"
                        name="file"
                        accept=".pdf,.jpg,.jpeg,.png,application/pdf,image/jpeg,image/png"
                        aria-label=(text.file_label)
                        aria-describedby="upload-error"
                    >
                    studio::picker(locale: locale, tool: Tool::Scan)
                    <p class="dropzone-hint">(locale.ocr_limits(default_engine))</p>
                    crate::workspace::file_row(locale: locale, kinds: KINDS)
                </div>
                <div class="form-actions">
                    <button type="submit" class="button primary" disabled=(true)>
                        (text.submit)
                    </button>
                </div>
                if !all_available {
                    <p class="hint model-unavailable">(text.partial_unavailable)</p>
                }
                <p id="upload-error" class="error" role="alert" hidden=(true)></p>
                <a class="return-to-job" hidden=(true)>(text.back_to_job)</a>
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
            crate::workspace::privacy_note(text: locale.ocr_privacy(default_engine))
            crate::workspace::bridge(job: job.clone())
            <div class="workspace-observer" hidden=(true)>
                jobs::job::observe(job: $(job.get()))
            </div>
            crate::workspace::review(locale: locale)
        </div>
        <noscript><p class="notice">(text.needs_javascript)</p></noscript>
    })
}

/// The OCR engine: a quiet group of native radios after a small label.
#[component]
async fn model_choice(cx: &Cx, locale: Locale, selected: Engine) -> Result<impl View> {
    let text = &locale.text().ocr;
    let ocr = context::<Ocr>(cx);
    Ok(view! {
        <fieldset class="model-choice">
            <legend class="visually-hidden">(text.model)</legend>
            <span class="model-choice-label" aria-hidden="true">(text.model)</span>
            for engine in Engine::ALL {
                <label>
                    <input
                        type="radio"
                        name="model"
                        value=(engine.as_str())
                        data-limits=(locale.ocr_limits(engine))
                        data-privacy=(locale.ocr_privacy(engine))
                        checked=(selected == engine)
                        disabled=(!ocr.engine_available(engine))
                    >
                    <span class="model-info">
                        <bdi
                            lang=(if engine == Engine::Drive {
                                "en"
                            } else {
                                locale.code()
                            })
                            dir=(if engine == Engine::Drive {
                                "ltr"
                            } else {
                                locale.dir()
                            })
                        >
                            (locale.ocr_engine(engine))
                        </bdi>
                        <small aria-hidden="true">
                            (locale
                                .text()
                                .desk
                                .pages
                                .replace("{n}", &engine.max_pages().to_string()))
                        </small>
                    </span>
                </label>
            }
        </fieldset>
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
        locale.text().ocr.name,
        locale.text().ocr.description.to_owned(),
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
                    (Tool::Scan.labels(locale).nav)
                </a>
                <a href=(studio::PAGE) download="fajr.pdf">
                    icon(data: icons::DOWNLOAD, size: 18)
                    (locale.text().desk.original)
                </a>
            </div>
        </section>
        crate::workspace::review_scripts(review: REVIEW_SCRIPT, upload: false)
    })
}
