//! Arabic text and document diacritization.

mod jobs;
use self::jobs::job::id;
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

use crate::result_controls::COPY_SCRIPT;
use crate::tools::diacritization::{
    Diacritization, EXTENSIONS, MAX_TEXT_CHARACTERS, MAX_UPLOAD_BYTES, Model,
};
use crate::workspace::FileKind;
use crate::{i18n::Locale, icons, meta::PageMeta, queue::Rejection};

pub(super) const SCRIPT: Asset = asset!("./diacritize.js");

/// The kinds of document this tool accepts, for the chosen file's icon.
const KINDS: &[FileKind] = &[FileKind::Document];

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    let locale = Locale::of(cx);
    let text = &locale.text().diacritization;
    let tool = context::<Diacritization>(cx);
    Ok(view! {
        <section class="workspace">
            <div class="container workspace-layout work diacritize">
                <div class="workspace-entry">
                    studio::heading(locale: locale, tool: Tool::Vowels)
                    if !tool.is_available() {
                        <div class="workspace-card">
                            <p class="notice" role="status">(text.unavailable)</p>
                        </div>
                    } else {
                        match tool.queue.availability(client_ip(cx)) {
                            Err(rejection) => {
                                <div class="workspace-card">
                                    <div class="notice">
                                        icon(data: icons::WARNING, size: 20)
                                        <div class="notice-body">
                                            <p>(locale.diacritization_rejection(rejection))</p>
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
                                editor(locale: locale, initial: None)
                            }
                        }
                    }
                </div>
                studio::card(locale: locale, tool: Tool::Vowels)
            </div>
        </section>
        <script src=(COPY_SCRIPT) defer=(true)></script>
        <script src=(crate::workspace::SCRIPT) defer=(true)></script>
        <script src=(SCRIPT) defer=(true)></script>
    })
}

/// The public tool is indexed; every job route is private.
pub(crate) fn meta(cx: &Cx, locale: Locale, origin: &str) -> Option<PageMeta> {
    PageMeta::tool(
        cx,
        locale,
        origin,
        &href!(page).resolve(cx),
        locale.text().diacritization.name,
        locale.text().diacritization.description.to_owned(),
        "UtilitiesApplication",
    )
}

/// One container holds the input and the output side by side, as in a translation tool. One model
/// choice serves both modes; a completed text job retains its original input.
#[component]
pub(super) async fn editor(
    cx: &Cx,
    locale: Locale,
    initial: Option<crate::queue::JobId>,
) -> Result<impl View> {
    let tool = context::<Diacritization>(cx);
    let document = initial.as_ref().and_then(|id| tool.queue.result(id));
    let source = document
        .as_ref()
        .and_then(|document| document.text.as_ref())
        .map_or_else(String::new, |text| text.source.clone());
    let model = document
        .as_ref()
        .map_or(Model::Shakkelha, |document| document.model);
    let document_mode = document
        .as_ref()
        .is_some_and(|document| document.text.is_none());
    let initial_job = initial
        .as_ref()
        .map_or_else(String::new, ToString::to_string);
    let initial_url = initial
        .as_ref()
        .map(|id| href!(jobs::job::page, id: id.clone()).resolve(cx));
    let cancel_url = initial
        .as_ref()
        .filter(|id| jobs::job::owns_job(cx, id))
        .map(|id| href!(jobs::job::cancel, id: id.clone()).resolve(cx));
    let job = signal(cx, || initial_job.clone());
    let restore_source = initial.is_some() && document.is_none();
    drop(document);
    Ok(view! {
        <div
            data-workspace="diacritization"
            data-initial-job=(initial_job)
            data-initial-url=(initial_url)
            data-cancel-url=(cancel_url)
            data-restore-source=(if restore_source { "true" } else { "false" })
            data-previous=(locale.text().workspace.previous_result)
            data-previous-model=(locale.text().workspace.previous_model)
        >
            <div class="diacritize-box">
                input_form(
                    locale: locale,
                    source: source,
                    model: model,
                    retry: initial.is_some(),
                    document_mode: document_mode,
                    source_needed: restore_source || document_mode
                )
                crate::workspace::review(locale: locale)
            </div>
            crate::workspace::privacy_note(text: locale.diacritization_privacy())
            crate::workspace::bridge(job: job.clone())
            <div class="workspace-observer" hidden=(initial.is_none())>
                jobs::job::observe(job: $(job.get()))
            </div>
        </div>
        <noscript>
            <p class="notice">(locale.text().diacritization.needs_javascript)</p>
        </noscript>
    })
}

#[component]
async fn input_form(
    cx: &Cx,
    locale: Locale,
    source: String,
    model: Model,
    retry: bool,
    document_mode: bool,
    source_needed: bool,
) -> Result<impl View> {
    let text = &locale.text().diacritization;
    Ok(view! {
        <form
            id="diacritize-form"
            class="diacritize-form"
            method="post"
            action=(href!(page))
            novalidate=(true)
            data-reserve=(href!(jobs::reserve))
            data-retry=(if retry { "true" } else { "false" })
            data-initial-mode=(if document_mode { "document" } else { "text" })
            data-reserving=(locale.text().workspace.reserving)
            data-validating=(locale.text().workspace.validating)
            data-observing=(locale.text().workspace.observing)
            data-bytes=(locale.text().workspace.bytes)
            data-kilobytes=(locale.text().workspace.kilobytes)
            data-megabytes=(locale.text().workspace.megabytes)
            data-extensions=(EXTENSIONS.join(","))
            data-max-bytes=(MAX_UPLOAD_BYTES)
            data-max-characters=(MAX_TEXT_CHARACTERS)
            data-count=(text.character_count)
            data-text-limit=(locale.diacritization_text_limit())
            data-text-missing=(text.text_missing)
            data-missing=(text.missing)
            data-wrong-type=(text.wrong_type)
            data-wrong-file=(text.wrong_file)
            data-too-large=(locale.too_large())
            data-failed=(text.upload_failed)
            data-model-unavailable=(text.model_unavailable)
            data-uploading=(text.uploading)
            data-submitting=(text.submitting)
            data-cancelling=(text.cancelling)
            data-cancelled=(locale.text().cancelled_user)
            data-cancel-failed=(text.cancel_failed)
        >
            mode_tabs(locale: locale)
            model_choice(locale: locale, model: model)
            text_input(locale: locale, source: source)
            document_input(locale: locale)
            <p id="diacritize-error" class="error" role="alert" hidden=(true)></p>
            <a class="return-to-job" hidden=(true)>(text.back_to_job)</a>
            if source_needed {
                <p class="hint source-needed">
                    (locale.text().workspace.source_needed)
                </p>
            }
            <div class="diacritize-foot">
                <div class="form-actions">
                    <button
                        type="submit"
                        class="button primary"
                        data-mode="text"
                        disabled=(true)
                    >
                        (text.submit_text)
                    </button>
                    <button
                        type="submit"
                        class="button primary"
                        data-mode="document"
                        disabled=(true)
                        hidden=(true)
                    >
                        (text.submit_document)
                    </button>
                </div>
            </div>
            <div class="upload-progress" hidden=(true)>
                <progress max="100" value="0" aria-label=(text.uploading)></progress>
                <p id="job-status" class="submission-status" role="status"></p>
                <p class="submission-percent" dir="ltr"></p>
                <button type="button" class="button secondary compact cancel-upload">
                    (text.cancel)
                </button>
                crate::workspace::progress_links(
                    locale: locale,
                    keep_open: text.keep_open
                )
            </div>
        </form>
    })
}

/// The text: a borderless field under the tabs, with a small line at its foot: while the text
/// already has diacritics, a note that they will be replaced, then the character count.
#[component]
async fn text_input(cx: &Cx, locale: Locale, source: String) -> Result<impl View> {
    let text = &locale.text().diacritization;
    let count = source.chars().count();
    let marked = has_marks(&source);
    // The count runs in the page's direction with each number isolated left to right, so Arabic
    // reads the current count before the limit. The script keeps this shape.
    let (before, rest) = text
        .character_count
        .split_once("{count}")
        .unwrap_or_default();
    let (between, after) = rest.split_once("{max}").unwrap_or_default();
    Ok(view! {
        <div id="diacritize-text-panel" class="diacritize-panel">
            <label class="reading-label" for="source-text">(text.source_label)</label>
            <textarea
                id="source-text"
                class="diacritize-text"
                name="text"
                dir="auto"
                rows="7"
                placeholder=(text.placeholder)
                aria-describedby=(if marked {
                    "text-limit text-count text-marks diacritize-error"
                } else {
                    "text-limit text-count diacritize-error"
                })
            >
                "\n"
                (source)
            </textarea>
            <div class="diacritize-meta">
                <button type="button" data-insert=(studio::STORY)>
                    (locale.text().desk.insert)
                </button>
                <button type="button" data-clear="" hidden=(true)>
                    (locale.text().desk.clear)
                </button>
                <p id="text-marks" class="diacritize-marks" hidden=(!marked)>
                    (text.marks_note)
                </p>
                <p
                    id="text-count"
                    class="diacritize-count"
                    aria-label=(locale.diacritization_count(count))
                >
                    (before)
                    <bdi dir="ltr">(count.to_string())</bdi>
                    (between)
                    <bdi dir="ltr">(MAX_TEXT_CHARACTERS.to_string())</bdi>
                    (after)
                </p>
            </div>
            <p id="text-limit" class="visually-hidden">
                (locale.diacritization_text_limit())
            </p>
        </div>
    })
}

/// Whether `text` has any of the common diacritics a run replaces (U+064B to U+0652).
fn has_marks(text: &str) -> bool {
    text.chars().any(|c| ('\u{064b}'..='\u{0652}').contains(&c))
}

#[component]
async fn document_input(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = &locale.text().diacritization;
    Ok(view! {
        <div id="diacritize-document-panel" class="diacritize-panel" hidden=(true)>
            <div class="dropzone">
                <input
                    id="document"
                    type="file"
                    name="file"
                    accept=".txt,.docx,text/plain,application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    aria-label=(text.file_label)
                    aria-describedby="diacritize-error"
                >
                studio::picker(locale: locale, tool: Tool::Vowels)
                <p class="dropzone-hint">(locale.diacritization_limits())</p>
                crate::workspace::file_row(locale: locale, kinds: KINDS)
            </div>
        </div>
    })
}

/// Mode selection stays above the model in both modes.
#[component]
async fn mode_tabs(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = &locale.text().diacritization;
    Ok(view! {
        <fieldset class="diacritize-top diacritize-modes">
            <legend class="visually-hidden">(text.input_mode)</legend>
            <div class="diacritize-choices">
                <label>
                    <input
                        type="radio"
                        name="input_mode"
                        value="text"
                        checked=(true)
                        aria-controls="diacritize-text-panel"
                    >
                    <span>(text.text_mode)</span>
                </label>
                <label>
                    <input
                        type="radio"
                        name="input_mode"
                        value="document"
                        aria-controls="diacritize-document-panel"
                    >
                    <span>(text.document_mode)</span>
                </label>
            </div>
            <span class="mode-hint">
                <span>
                    (locale
                        .text()
                        .desk
                        .limit
                        .replace("{n}", &MAX_TEXT_CHARACTERS.to_string()))
                </span>
                <bdi dir="ltr">(text.input_formats)</bdi>
            </span>
        </fieldset>
    })
}

/// The model: a quiet group of native radios after a small label, under a note when one of the two
/// is unavailable.
#[component]
async fn model_choice(cx: &Cx, locale: Locale, model: Model) -> Result<impl View> {
    let text = &locale.text().diacritization;
    let tool = context::<Diacritization>(cx);
    let shakkelha = tool.model_available(Model::Shakkelha);
    let catt = tool.model_available(Model::Catt);
    Ok(view! {
        if !shakkelha || !catt {
            <p class="hint model-unavailable">(text.model_unavailable)</p>
        }
        <fieldset class="model-choice">
            <legend class="visually-hidden">(text.model)</legend>
            // The legend names the group; this shows the same word in the row in every engine.
            <span class="model-choice-label" aria-hidden="true">(text.model)</span>
            <label>
                <input
                    type="radio"
                    name="model"
                    value=(Model::Shakkelha.as_str())
                    checked=(model == Model::Shakkelha)
                    disabled=(!shakkelha)
                >
                <bdi lang="ar" dir="rtl">(text.shakkelha)</bdi>
            </label>
            <label>
                <input
                    type="radio"
                    name="model"
                    value=(Model::Catt.as_str())
                    checked=(model == Model::Catt)
                    disabled=(!catt)
                >
                <bdi lang="en" dir="ltr">(text.catt)</bdi>
            </label>
        </fieldset>
    })
}

#[page("./sample")]
pub(crate) async fn sample(cx: &Cx) -> Result<impl View> {
    let locale = Locale::of(cx);
    let text = &locale.text().diacritization;
    let desk = &locale.text().desk;
    Ok(view! {
        <section class="container sample-result" id="sample-vowels">
            <div class="result-heading">
                studio::example_heading(locale: locale, tool: Tool::Vowels)
                <div class="result-actions">
                    <button
                        type="button"
                        class="button ghost compact"
                        data-example-copy=""
                    >
                        icon(data: icons::COPY, size: 16)
                        (desk.copy)
                    </button>
                    <a
                        class="button primary compact"
                        download="fajr.txt"
                        href=(asset!("./samples/shakkelha.txt"))
                        data-format="txt"
                    >
                        icon(data: icons::DOWNLOAD, size: 16)
                        "TXT"
                    </a>
                    <a
                        class="button ghost compact"
                        download="fajr.docx"
                        href=(asset!("./samples/shakkelha.docx"))
                        data-format="docx"
                    >
                        icon(data: icons::DOWNLOAD, size: 16)
                        "DOCX"
                    </a>
                </div>
            </div>
            <section class="comparison">
                sample_controls(locale: locale)
                <section>
                    <div class="pane-heading">
                        <h2>(text.source_label)</h2>
                        <a
                            class="icon-button"
                            download="fajr.txt"
                            href=(asset!("./samples/fajr.txt"))
                            aria-label=(desk.original)
                        >
                            icon(data: icons::DOWNLOAD, size: 18)
                        </a>
                    </div>
                    <p lang="ar" dir="rtl">(studio::STORY)</p>
                </section>
                <section>
                    <div class="pane-heading">
                        <h2>(text.result_label)</h2>
                        <button
                            class="icon-button"
                            type="button"
                            data-example-copy=""
                            aria-label=(desk.copy)
                        >
                            icon(data: icons::COPY, size: 18)
                        </button>
                    </div>
                    <p id="marked" class="marks" lang="ar" dir="rtl">
                        (studio::SHAKKELHA)
                    </p>
                </section>
                crate::result_controls::copy_feedback(locale: locale)
            </section>
            <div class="sample-links">
                <a href=(href!(page))>
                    <span class="forward">icon(data: icons::BACK, size: 18)</span>
                    (desk.vowels.nav)
                </a>
            </div>
        </section>
        <script src=(COPY_SCRIPT) defer=(true)></script>
    })
}

#[component]
async fn sample_controls(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = &locale.text().diacritization;
    let desk = &locale.text().desk;
    Ok(view! {
        <div class="compare-controls">
            <fieldset class="model-choice">
                <legend class="visually-hidden">(text.model)</legend>
                for (model, marked, plain_file, docx) in [
                    (
                        Model::Shakkelha,
                        studio::SHAKKELHA,
                        asset!("./samples/shakkelha.txt"),
                        asset!("./samples/shakkelha.docx"),
                    ),
                    (
                        Model::Catt,
                        studio::CATT,
                        asset!("./samples/catt.txt"),
                        asset!("./samples/catt.docx"),
                    ),
                ] {
                    <label>
                        <input
                            type="radio"
                            name="model"
                            value=(model.as_str())
                            checked=(model == Model::Shakkelha)
                            data-marked=(marked)
                            data-txt=(plain_file)
                            data-docx=(docx)
                        >
                        <bdi>(locale.diacritization_model(model))</bdi>
                    </label>
                }
            </fieldset>
            <label class="timestamps-choice">
                <input type="checkbox" checked=(true) data-marks="">
                (desk.color)
            </label>
        </div>
    })
}
