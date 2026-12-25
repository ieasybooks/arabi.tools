//! Reserves a transcription job before its file is uploaded, so a full queue or an unfinished
//! job is reported before the visitor spends time uploading.

pub(super) mod job;
use self::job::id;

use serde::{Deserialize, Serialize};
use topcoat::{
    Result,
    context::{Cx, context},
    cookie::{Cookies, cookies},
    router::{
        StatusCode,
        content::{Form, Json},
        href,
        request::client_ip,
        route,
    },
};

use crate::i18n::Locale;
use crate::queue::{Attempt, JobId, Rejection};
use crate::tools::transcription::{AudioProblem, Engine, Transcription};

/// Remembers only the job accepted in this browser, never one found by client address.
const COOKIE: &str = "transcription_job";

/// What the upload page's script receives from the job routes.
#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    /// Where to upload the file for a reserved job.
    Upload {
        job_id: String,
        next: String,
        upload: String,
        recover: String,
    },
    /// Whether the uncertain upload's reservation was safely released.
    Recovery { retry: bool },
    /// The page to show once the file is uploaded.
    Next { job_id: String, next: String },
    /// Why the request was refused, ready to show.
    Error {
        error: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        job: Option<String>,
    },
}

/// A reservation request from the upload page.
#[derive(Deserialize)]
struct Reservation {
    /// The browser tab's upload attempt, which lets it replace a reservation it lost.
    attempt: Option<String>,
    #[serde(default, deserialize_with = "explicit_model")]
    model: Option<String>,
}

// Topcoat treats empty optional fields as absent. Only an omitted model is
// allowed to inherit the upload selection or use the legacy Wit default.
fn explicit_model<'de, D: serde::Deserializer<'de>>(
    value: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

#[route(POST, with(crate::app::upload::limit()))]
pub(super) async fn reserve(
    cx: &Cx,
    reservation: Option<Form<Reservation>>,
) -> Result<(StatusCode, Json<Reply>)> {
    let transcription = context::<Transcription>(cx);
    let (attempt, model) = reservation.map_or((None, None), |Form(r)| (r.attempt, r.model));
    let engine = match model
        .as_deref()
        .map(|value| transcription.select(value))
        .transpose()
    {
        Ok(engine) => engine,
        Err(problem) => return Ok(refused(cx, problem)),
    };
    let attempt = attempt.and_then(|value| Attempt::parse(&value));
    Ok(
        match transcription.queue.reserve_with_engine(
            client_ip(cx),
            attempt,
            engine.map(Engine::as_str),
        ) {
            Ok(id) => {
                let upload = href!(job::upload, id: id.clone()).resolve(cx);
                let recover = href!(job::recover, id: id.clone()).resolve(cx);
                let next = href!(job::page, id: id.clone()).resolve(cx);
                (
                    StatusCode::OK,
                    Json(Reply::Upload {
                        job_id: id.to_string(),
                        next,
                        upload,
                        recover,
                    }),
                )
            }
            Err(rejection) => rejected(cx, rejection),
        },
    )
}

/// The cookie's job page, only while that job is unfinished. Reading it must not watch it
/// or extend its lifetime.
pub(super) fn unfinished_job(cx: &Cx) -> Option<String> {
    let id: JobId = cookies(cx).get(COOKIE)?.value().parse().ok()?;
    context::<Transcription>(cx)
        .queue
        .is_unfinished(&id)
        .then(|| href!(job::page, id: id).resolve(cx))
}

fn rejected(cx: &Cx, rejection: Rejection) -> (StatusCode, Json<Reply>) {
    (
        crate::workspace::rejection_status(rejection),
        Json(Reply::Error {
            error: Locale::of(cx).rejection(rejection).to_owned(),
            job: if rejection == Rejection::ActiveJob {
                unfinished_job(cx)
            } else {
                None
            },
        }),
    )
}

fn refused(cx: &Cx, problem: AudioProblem) -> (StatusCode, Json<Reply>) {
    let status = if problem == AudioProblem::ModelUnavailable {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (
        status,
        Json(Reply::Error {
            error: Locale::of(cx).audio_problem(problem),
            job: None,
        }),
    )
}
