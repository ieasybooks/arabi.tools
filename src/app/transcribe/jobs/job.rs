//! One transcription job: its upload, its live status page and its downloads.

use std::sync::Arc;

use tempfile::TempPath;
use topcoat::{
    Result,
    asset::{asset, asset_config},
    context::{Cx, context},
    cookie::{Cookie, Cookies, SameSite, cookies, time},
    icon::icon,
    router::{
        StatusCode,
        content::{
            Json,
            multipart::{Field, Multipart},
        },
        error::RouterErrorExt,
        href, module_param, page, route,
    },
    runtime::shard,
    view::{View, component, view},
};

use super::{COOKIE, Reply, refused, rejected};
use crate::app::download::Download;
use crate::app::transcribe;
use crate::i18n::Locale;
use crate::icons;
use crate::queue::{CancelReason, JobId, Status};
use crate::result_controls::{self, CopyAll, DownloadLink};
use crate::studio;
use crate::tools::transcription::{
    AudioProblem, DamagedRecording, DecodedTooLong, Engine, RenderedTranscript, Transcript,
    Transcription, check_audio, download_name, has_accepted_extension,
};

module_param!(pub id: JobId else not_found);

#[page]
pub(super) async fn page(cx: &Cx) -> Result<impl View> {
    let id = id(cx)?.clone();
    let locale = Locale::of(cx);
    crate::workspace::private_response(cx);
    let watch = context::<Transcription>(cx).queue.watch(&id);
    let exists = watch.is_some();
    let updates = crate::workspace::live_job(cx, id, watch, move |id, status| {
        view! { job_status(locale: locale, id: id, status: status, embedded: false) }
    });
    Ok(view! {
        crate::workspace::review_scripts(
            review: transcribe::REVIEW_SCRIPT,
            upload: false
        )
        crate::app::tool_hero(
            locale: locale,
            name: locale.text().transcription.name,
            lead: None
        )
        <section class="workspace">
            <div class="container workspace-layout">
                if exists {
                    (updates)
                } else {
                    (StatusCode::NOT_FOUND)
                    <p class="notice">(locale.text().workspace.missing)</p>
                    <a class="button secondary" href=(href!(transcribe::page))>
                        (locale.text().transcription.another)
                    </a>
                }
            </div>
        </section>
    })
}

/// A job link is the existing read capability. The shard observes it without starting another job.
#[shard("/transcribe/observe")]
pub(crate) async fn observe(cx: &Cx, job: String) -> Result<impl View> {
    let locale = Locale::of(cx);
    let queue = &context::<Transcription>(cx).queue;
    crate::workspace::observe(cx, &job, queue, move |id, status| {
        view! { job_status(locale: locale, id: id, status: status, embedded: true) }
    })
}

#[component]
async fn job_status(
    cx: &Cx,
    locale: Locale,
    id: JobId,
    status: Status<Transcript>,
    embedded: bool,
) -> Result<impl View> {
    let text = &locale.text().transcription;
    let finished = status.is_finished();
    let transcript = match &status {
        Status::Done(result) => Some((result.engine, result.localized(locale))),
        _ => None,
    };
    let partial = transcript
        .as_ref()
        .is_some_and(|(_, result)| result.is_partial());
    let queue = &context::<Transcription>(cx).queue;
    let engine = queue.job_engine(&id).as_deref().and_then(Engine::parse);
    let message = match &status {
        Status::Reserved => text.reserved.to_owned(),
        Status::Waiting { position } => locale.waiting(*position),
        Status::Running { .. } => text.running.to_owned(),
        Status::Done(_) if partial => text.partial.to_owned(),
        Status::Done(_) => text.done.to_owned(),
        Status::Failed => failure_message(cx, locale, &id, engine),
        Status::Cancelled(CancelReason::User) => locale.text().cancelled_user.to_owned(),
        Status::Cancelled(CancelReason::Unwatched) => text.cancelled_unwatched.to_owned(),
        Status::Cancelled(CancelReason::Shutdown) => text.cancelled_shutdown.to_owned(),
    };
    let (phase, state, state_icon) = if partial {
        ("completed", "partial", Some(icons::WARNING))
    } else {
        crate::workspace::job_state(&status)
    };
    let percent = match status {
        Status::Running { percent, .. } => Some(percent),
        _ => None,
    };
    let keep_open = matches!(status, Status::Waiting { .. } | Status::Running { .. });
    Ok(view! {
        <div
            class="job"
            data-state=(state)
            data-job-id=(id.to_string())
            data-phase=(phase)
            data-update=(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis())
        >
            <div class="job-heading">
                if let Some(state_icon) = state_icon {
                    <span class="job-icon">icon(data: state_icon, size: 20)</span>
                }
                // Topcoat preserves this node across live updates. Only status text belongs
                // here, so percentage updates do not repeat the polite announcement.
                <p
                    id=((!embedded).then_some("job-status"))
                    class="status"
                    role=((!embedded).then_some("status"))
                >
                    (message)
                </p>
                if let Some(percent) = percent {
                    <p class="percent">(locale.percent(percent))</p>
                }
            </div>
            if let Some(percent) = percent {
                <progress max="100" value=(percent) aria-labelledby="job-status"></progress>
            }
            if keep_open {
                <p class="keep-open">
                    icon(data: icons::WARNING, size: 20)
                    <span>(text.keep_open)</span>
                </p>
            }
            if let Some((engine, transcript)) = transcript {
                result(
                    engine: engine,
                    locale: locale,
                    id: id,
                    transcript: transcript,
                    embedded: embedded
                )
            } else if !embedded {
                // The job's own page has no input to carry the line before a result.
                crate::workspace::privacy_note(text: locale.audio_privacy(engine))
            }
        </div>
        if finished {
            <p class="another">
                <a
                    class=(if matches!(state, "done" | "partial") {
                        "button secondary"
                    } else {
                        "button primary"
                    })
                    href=(href!(transcribe::page))
                >
                    (text.another)
                </a>
            </p>
        }
    })
}

fn failure_message(cx: &Cx, locale: Locale, id: &JobId, engine: Option<Engine>) -> String {
    let text = &locale.text().transcription;
    match context::<Transcription>(cx).queue.failure(id) {
        Some(error) if error.is::<DamagedRecording>() => text.damaged.to_owned(),
        Some(error) if engine == Some(Engine::TinyAsr) && error.is::<DecodedTooLong>() => {
            locale.audio_problem(AudioProblem::TooLong(Engine::TinyAsr))
        }
        _ => text.failed.to_owned(),
    }
}

/// A finished job's header, its toolbar (reading controls, then search) and transcript, with the
/// page's privacy line at its foot. A matching folded input bar takes over the name visually.
#[component]
async fn result(
    cx: &Cx,
    locale: Locale,
    id: JobId,
    engine: Engine,
    transcript: Arc<RenderedTranscript>,
    embedded: bool,
) -> Result<impl View> {
    let text = &locale.text().transcription;
    let downloads = vec![
        DownloadLink {
            label: if transcript.is_partial() {
                text.partial_text
            } else {
                text.download_text
            },
            href: href!(download_text, id: id.clone()).resolve(cx),
        },
        DownloadLink {
            label: if transcript.is_partial() {
                text.partial_srt
            } else {
                text.download_srt
            },
            href: href!(download_srt, id: id.clone()).resolve(cx),
        },
    ];
    Ok(view! {
        reader(
            locale: locale,
            id: id.to_string(),
            transcript: transcript,
            downloads: downloads,
            embedded: embedded,
            engine: Some(engine)
        )
    })
}

#[component]
pub(in crate::app::transcribe) async fn example(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = &locale.text().transcription;
    let srt = include_str!("../../samples/fajr.srt");
    let transcript = Arc::new(RenderedTranscript {
        name: locale.text().desk.title.to_owned(),
        language: "ar".to_owned(),
        text: studio::TRANSCRIPT.to_owned(),
        srt: srt.to_owned(),
        cues: srt
            .trim()
            .split("\n\n")
            .map(|block| {
                let mut lines = block.lines();
                let (start, end) = lines.nth(1).unwrap().split_once(" --> ").unwrap();
                crate::tools::transcription::Cue {
                    gap: false,
                    start: start.to_owned(),
                    end: end.to_owned(),
                    text: lines.collect::<Vec<_>>().join(" "),
                }
            })
            .collect(),
    });
    let downloads = vec![
        DownloadLink {
            label: text.download_text,
            href: asset_config(cx).resolve(cx, asset!("../../samples/transcript.txt")),
        },
        DownloadLink {
            label: text.download_srt,
            href: asset_config(cx).resolve(cx, asset!("../../samples/fajr.srt")),
        },
    ];
    Ok(view! {
        reader(
            locale: locale,
            id: "sample".to_owned(),
            transcript: transcript,
            downloads: downloads,
            embedded: false,
            engine: None
        )
    })
}

#[component]
async fn reader(
    cx: &Cx,
    locale: Locale,
    id: String,
    transcript: Arc<RenderedTranscript>,
    downloads: Vec<DownloadLink>,
    embedded: bool,
    engine: Option<Engine>,
) -> Result<impl View> {
    let text = &locale.text().transcription;
    let review = &locale.text().review;
    let example = engine.is_none();
    // JSON escapes line endings that HTML attribute parsing would normalize.
    let copy_override = transcript_copy_override(&transcript)
        .map(serde_json::to_string)
        .transpose()?;
    // The time column is as wide as the longest start time, so every cue's text lines up.
    let time_chars = transcript
        .cues
        .iter()
        .map(|cue| short_time(&cue.start).len())
        .max()
        .unwrap_or(4);
    Ok(view! {
        <div
            class="result transcript-result"
            data-result="transcript"
            data-model=(engine.map(Locale::audio_engine))
            data-job-id=(id.as_str())
            data-copy-text=(copy_override)
        >
            result_controls::result_header(
                locale: locale,
                name: transcript.name.clone(),
                copy: Some(CopyAll::Transcript),
                example: example.then_some(studio::Tool::Audio),
                downloads: downloads
            )
            if embedded && transcript.is_partial() {
                <p class="keep-open partial-warning">
                    icon(data: icons::WARNING, size: 20)
                    <span>(text.partial)</span>
                </p>
            }
            if !transcript.cues.is_empty() {
                studio::player(locale: locale, example: example)
            }
            <div class="result-toolbar">
                reading_controls(locale: locale, transcript: transcript.clone())
                result_controls::search_toolbar(
                    locale: locale,
                    label: review.search_transcript
                )
            </div>
            result_controls::copy_feedback(locale: locale)
            if transcript.text.trim().is_empty() {
                <p>(text.no_speech)</p>
            } else {
                <h2 class="visually-hidden">(text.transcript_title)</h2>
                // Rows run in the transcript's direction, so each time sits beside its text.
                <ol
                    class="cues"
                    role="list"
                    aria-label=(text.transcript_title)
                    tabindex="0"
                    dir=(text_direction(&transcript.language))
                    style=(format!("--time-chars: {time_chars}"))
                >
                    for (number, cue) in (1..).zip(&transcript.cues) {
                        <li
                            class="cue"
                            data-cue=(number.to_string())
                            data-start=(cue.start.replace(',', "."))
                            id=(format!("transcript-{id}-cue-{number}"))
                        >
                            cue_time(
                                locale: locale,
                                number: number,
                                start: cue.start.clone()
                            )
                            <p
                                class="cue-text"
                                dir="auto"
                                lang=(if cue.gap {
                                    locale.code()
                                } else {
                                    transcript.language.as_str()
                                })
                            >
                                (cue.text.as_str())
                            </p>
                            <button
                                type="button"
                                class="button ghost compact copy-cue"
                                data-copy-cue=(true)
                                aria-label=(review.copy_cue)
                                hidden=(true)
                            >
                                icon(data: icons::COPY, size: 16)
                                <span>(review.copy)</span>
                            </button>
                        </li>
                    }
                </ol>
            }
            if engine.is_some() {
                crate::workspace::privacy_note(text: locale.audio_privacy(engine))
            }
        </div>
    })
}

#[component]
async fn cue_time(cx: &Cx, locale: Locale, number: usize, start: String) -> Result<impl View> {
    Ok(view! {
        <p class="cue-time">
            <button
                class="cue-seek"
                type="button"
                hidden=(true)
                aria-label=(format!(
                    "{} {}",
                    locale.text().desk.play_from,
                    short_time(&start),
                ))
            >
                icon(data: icons::PLAY, size: 14)
            </button>
            <span class="cue-number visually-hidden">(number.to_string())</span>
            <bdi dir="ltr" data-cue-time=(true)>(short_time(&start))</bdi>
        </p>
    })
}

/// The start of the toolbar: the timestamps switch, then the cue picker, each cue named by its
/// short start time.
#[component]
async fn reading_controls(
    cx: &Cx,
    locale: Locale,
    transcript: Arc<RenderedTranscript>,
) -> Result<impl View> {
    let text = &locale.text().review;
    Ok(view! {
        <div class="transcript-actions" data-transcript-controls=(true) hidden=(true)>
            if !transcript.cues.is_empty() {
                <label class="timestamps-choice">
                    <input type="checkbox" data-show-timestamps=(true) checked=(true)>
                    (text.show_timestamps)
                </label>
                <label class="cue-choice">
                    <span class="visually-hidden">(text.go_to_cue)</span>
                    <select data-cue-select=(true)>
                        for (number, cue) in (1..).zip(&transcript.cues) {
                            <option value=(number.to_string())>
                                (text
                                    .cue_at
                                    .replace("{number}", &number.to_string())
                                    .replace(
                                        "{time}",
                                        &format!("\u{2066}{}\u{2069}", short_time(&cue.start)),
                                    ))
                            </option>
                        }
                    </select>
                </label>
            }
        </div>
    })
}

/// A cue's start time as a reader expects it, from the SRT form `HH:MM:SS,mmm`: `0:03`,
/// `12:45` or `1:02:03`. The rows, the cue picker and search show this; the precise time stays in
/// the SRT file. Playback uses a separate, non-visible media timestamp.
fn short_time(srt: &str) -> String {
    let clock = srt.split_once(',').map_or(srt, |(clock, _)| clock);
    let mut parts = clock
        .split(':')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let (hours, minutes, seconds) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The direction of text in a transcript's language.
fn text_direction(language: &str) -> &'static str {
    if matches!(language, "ar" | "fa" | "he" | "ps" | "ur" | "yi") {
        "rtl"
    } else {
        "ltr"
    }
}

/// Normally TXT is the cue text plus a newline per cue. SRT parsing can fold
/// internal newlines, so retain the exact TXT only when it cannot be rebuilt.
/// This avoids a second full transcript in ordinary result markup.
fn transcript_copy_override(transcript: &RenderedTranscript) -> Option<&str> {
    let mut remaining = transcript.text.as_str();
    for cue in &transcript.cues {
        let Some(rest) = remaining
            .strip_prefix(&cue.text)
            .and_then(|rest| rest.strip_prefix('\n'))
        else {
            return Some(&transcript.text);
        };
        remaining = rest;
    }
    (!remaining.is_empty()).then_some(transcript.text.as_str())
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::tools::transcription::Cue;

    #[test]
    fn cue_times_read_like_a_clock() {
        assert_eq!(short_time("00:00:03,046"), "0:03");
        assert_eq!(short_time("00:12:45,999"), "12:45");
        assert_eq!(short_time("01:02:03,500"), "1:02:03");
        assert_eq!(short_time("02:59:59,000"), "2:59:59");
    }

    #[test]
    fn copy_preserves_txt_even_when_srt_cues_fold_lines() {
        let mut transcript = RenderedTranscript {
            name: "lesson".into(),
            language: "ar".into(),
            text: "كِتَاب\nhello & <b>\n".into(),
            srt: String::new(),
            cues: ["كِتَاب", "hello & <b>"]
                .into_iter()
                .map(|text| Cue {
                    gap: false,
                    start: "00:00:00,000".into(),
                    end: "00:00:01,000".into(),
                    text: text.into(),
                })
                .collect(),
        };
        assert_eq!(transcript_copy_override(&transcript), None);
        transcript.text = "كِتَاب\nhello &\n<b>\n".into();
        assert_eq!(
            transcript_copy_override(&transcript),
            Some("كِتَاب\nhello &\n<b>\n")
        );
        transcript.cues.clear();
        transcript.text.clear();
        assert_eq!(transcript_copy_override(&transcript), None);
    }
}

/// Resolves an uncertain upload without releasing receiving or accepted work.
#[route(POST "./recover", with(crate::app::upload::limit()))]
pub(super) async fn recover(cx: &Cx) -> Result<Json<Reply>> {
    crate::workspace::private_response(cx);
    let retry = context::<Transcription>(cx).queue.recover_upload(id(cx)?);
    Ok(Json(Reply::Recovery { retry }))
}

/// Receives the file for a reserved job and queues the job.
#[route(POST "./audio", with(crate::app::upload::limit()))]
pub(super) async fn upload(cx: &Cx, mut form: Multipart) -> Result<(StatusCode, Json<Reply>)> {
    let transcription = context::<Transcription>(cx);
    let id = id(cx)?;
    let upload = match transcription.queue.begin_upload(id) {
        Ok(upload) => upload,
        Err(rejection) => return Ok(rejected(cx, rejection)),
    };
    let recording = match receive(&mut form, transcription, upload.engine()).await? {
        Ok(recording) => recording,
        Err(problem) => return Ok(refused(cx, problem)),
    };
    let Some(language) = transcription.language(recording.engine, recording.language.as_deref())
    else {
        return Err(topcoat::router::error::bad_request("unknown language").into());
    };
    let audio = match check_audio(recording.path, recording.engine).await {
        Ok(audio) => audio,
        Err(problem) => return Ok(refused(cx, problem)),
    };
    Ok(
        match language.submit(upload, audio, download_name(&recording.name)) {
            Ok(()) => {
                cookies(cx).add(
                    Cookie::build((COOKIE, id.to_string()))
                        .path("/")
                        .same_site(SameSite::Lax)
                        .http_only(true)
                        .max_age(time::Duration::hours(4))
                        .build(),
                );
                (
                    StatusCode::OK,
                    Json(Reply::Next {
                        job_id: id.to_string(),
                        next: href!(page, id: id.clone()).resolve(cx),
                    }),
                )
            }
            Err(rejection) => rejected(cx, rejection),
        },
    )
}

struct Recording {
    path: TempPath,
    name: String,
    language: Option<String>,
    engine: Engine,
}

async fn receive(
    form: &mut Multipart,
    transcription: &Transcription,
    reserved: Option<&str>,
) -> Result<Result<Recording, AudioProblem>> {
    let reserved = match reserved
        .map(|value| transcription.select(value))
        .transpose()
    {
        Ok(engine) => engine,
        Err(problem) => return Ok(Err(problem)),
    };
    let mut engine = None;
    let mut language = None;
    let mut audio = None;
    while let Some(mut field) = form.next_field().await? {
        match field.name() {
            Some("model") => {
                let Some(value) = crate::app::upload::model(&mut field).await? else {
                    return Ok(Err(AudioProblem::InvalidModel));
                };
                if engine.is_some() || reserved.is_some_and(|e| e.as_str() != value) {
                    return Ok(Err(AudioProblem::InvalidModel));
                }
                engine = match transcription.select(&value) {
                    Ok(chosen) => Some(chosen),
                    Err(problem) => return Ok(Err(problem)),
                };
            }
            Some("language") => language = Some(field.text().await?),
            Some("file") => {
                let file_name = field.file_name().unwrap_or_default().to_owned();
                if audio.is_some() || !has_accepted_extension(&file_name) {
                    return Ok(Err(AudioProblem::WrongType));
                }
                let Some(path) = save(&mut field).await? else {
                    return Ok(Err(AudioProblem::TooLarge(
                        engine.or(reserved).unwrap_or(Engine::Wit),
                    )));
                };
                audio = Some((path, file_name));
            }
            _ => {}
        }
    }
    Ok(match audio {
        Some((path, name)) => Ok(Recording {
            path,
            name,
            language,
            engine: engine.or(reserved).unwrap_or(Engine::Wit),
        }),
        None => Err(AudioProblem::Missing),
    })
}

/// Saves `field` to a temporary file, or returns `None` once it passes the size limit.
async fn save(field: &mut Field<'_>) -> Result<Option<TempPath>> {
    let (file, path) = tempfile::Builder::new()
        .prefix("upload-")
        .tempfile()?
        .into_parts();
    let saved = crate::app::upload::save(field, tokio::fs::File::from_std(file)).await?;
    Ok(saved.then_some(path))
}

#[route(GET "./transcript.txt")]
async fn download_text(cx: &Cx) -> Result<Download> {
    download(cx, "txt", "text/plain; charset=utf-8", |result| {
        &result.text
    })
}

#[route(GET "./transcript.srt")]
async fn download_srt(cx: &Cx) -> Result<Download> {
    download(cx, "srt", "application/x-subrip; charset=utf-8", |result| {
        &result.srt
    })
}

fn download(
    cx: &Cx,
    extension: &str,
    content_type: &'static str,
    body: fn(&RenderedTranscript) -> &str,
) -> Result<Download> {
    let result = context::<Transcription>(cx)
        .queue
        .result(id(cx)?)
        .ok_or_not_found()?
        .localized(Locale::of(cx));
    let (suffix, fallback_stem) = if result.is_partial() {
        ("-partial", "transcript-partial")
    } else {
        ("", "transcript")
    };
    Ok(Download {
        fallback_stem,
        file_name: format!("{}{suffix}.{extension}", result.name),
        content_type,
        body: body(&result).as_bytes().to_owned(),
    })
}
