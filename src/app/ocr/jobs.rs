//! Reserves a OCR job before its file is uploaded, so a full queue or an unfinished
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
use crate::tools::ocr::{Engine, Ocr};

/// Remembers only the job accepted in this browser, never one found by client address.
const COOKIE: &str = "ocr_job";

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
    /// The selected OCR engine, recorded on the reservation so recovery pages match it.
    model: Option<String>,
}

#[route(POST, with(crate::app::upload_limit()))]
pub(super) async fn reserve(
    cx: &Cx,
    reservation: Option<Form<Reservation>>,
) -> Result<(StatusCode, Json<Reply>)> {
    let ocr = context::<Ocr>(cx);
    if !ocr.is_available() {
        return Ok(unavailable(cx));
    }
    let locale = Locale::of(cx);
    let (attempt, model) = reservation.map_or((None, None), |Form(reservation)| {
        (reservation.attempt, reservation.model)
    });
    let engine = match model.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        None => None,
        Some(value) => {
            let Ok(chosen) = value.parse::<Engine>() else {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(Reply::Error {
                        error: locale.text().ocr.choose_model.to_owned(),
                        job: None,
                    }),
                ));
            };
            if !ocr.engine_available(chosen) {
                return Ok((
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(Reply::Error {
                        error: locale.text().ocr.model_unavailable.to_owned(),
                        job: None,
                    }),
                ));
            }
            Some(chosen)
        }
    };
    let attempt = attempt.and_then(|attempt| Attempt::parse(&attempt));
    Ok(
        match ocr
            .queue
            .reserve_with_engine(client_ip(cx), attempt, engine.map(Engine::as_str))
        {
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
    context::<Ocr>(cx)
        .queue
        .is_unfinished(&id)
        .then(|| href!(job::page, id: id).resolve(cx))
}

fn rejected(cx: &Cx, rejection: Rejection) -> (StatusCode, Json<Reply>) {
    let status = match rejection {
        Rejection::Closed | Rejection::Full => StatusCode::SERVICE_UNAVAILABLE,
        Rejection::ActiveJob => StatusCode::TOO_MANY_REQUESTS,
        Rejection::NoReservation => StatusCode::CONFLICT,
    };
    (
        status,
        Json(Reply::Error {
            error: Locale::of(cx).ocr_rejection(rejection).to_owned(),
            job: if rejection == Rejection::ActiveJob {
                unfinished_job(cx)
            } else {
                None
            },
        }),
    )
}

fn unavailable(cx: &Cx) -> (StatusCode, Json<Reply>) {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(Reply::Error {
            error: Locale::of(cx).text().ocr.unavailable.into(),
            job: None,
        }),
    )
}
