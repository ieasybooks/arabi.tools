//! Reserves a slot before accepting text or uploading a document.

pub(super) mod job;
use self::job::id;

use serde::{Deserialize, Serialize};
use topcoat::{
    Result,
    context::{Cx, context},
    cookie::{Cookie, Cookies, SameSite, signed_cookies, time},
    router::{
        StatusCode,
        content::{Form, Json},
        href,
        request::client_ip,
        route,
    },
};

use crate::{
    i18n::Locale,
    queue::{Attempt, JobId, Rejection},
    tools::diacritization::Diacritization,
};

const COOKIE: &str = "diacritize_job";

#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    Upload {
        job_id: String,
        next: String,
        upload: String,
        text: String,
        cancel: String,
    },
    Next {
        job_id: String,
        next: String,
    },
    Error {
        error: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        job: Option<String>,
    },
}

#[derive(Deserialize)]
struct Reservation {
    attempt: Option<String>,
}

#[route(POST, with(crate::app::TEXT_LIMIT))]
pub(super) async fn reserve(
    cx: &Cx,
    reservation: Option<Form<Reservation>>,
) -> Result<(StatusCode, Json<Reply>)> {
    let tool = context::<Diacritization>(cx);
    if !tool.is_available() {
        return Ok(unavailable(cx));
    }
    let attempt = reservation
        .and_then(|Form(r)| r.attempt)
        .and_then(|attempt| Attempt::parse(&attempt));
    Ok(match tool.queue.reserve(client_ip(cx), attempt) {
        Ok(id) => {
            remember(cx, &id);
            (
                StatusCode::OK,
                Json(Reply::Upload {
                    job_id: id.to_string(),
                    next: href!(job::page, id: id.clone()).resolve(cx),
                    upload: href!(job::upload, id: id.clone()).resolve(cx),
                    text: href!(job::submit_text, id: id.clone()).resolve(cx),
                    cancel: href!(job::cancel, id: id).resolve(cx),
                }),
            )
        }
        Err(rejection) => rejected(cx, rejection),
    })
}

/// Issue the cancellation cookie only at reservation. A delayed submission
/// response must not replace the cookie for a newer job.
fn remember(cx: &Cx, id: &JobId) {
    signed_cookies(cx).add(
        Cookie::build((COOKIE, id.to_string()))
            .path("/")
            .same_site(SameSite::Lax)
            .http_only(true)
            .max_age(time::Duration::hours(4))
            .build(),
    );
}

pub(super) fn unfinished_job(cx: &Cx) -> Option<String> {
    let id: JobId = signed_cookies(cx).get(COOKIE)?.value().parse().ok()?;
    context::<Diacritization>(cx)
        .queue
        .is_unfinished(&id)
        .then(|| href!(job::page, id: id).resolve(cx))
}

fn error(status: StatusCode, message: impl Into<String>) -> (StatusCode, Json<Reply>) {
    (
        status,
        Json(Reply::Error {
            error: message.into(),
            job: None,
        }),
    )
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
            error: Locale::of(cx).diacritization_rejection(rejection).into(),
            job: if rejection == Rejection::ActiveJob {
                unfinished_job(cx)
            } else {
                None
            },
        }),
    )
}

fn unavailable(cx: &Cx) -> (StatusCode, Json<Reply>) {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        Locale::of(cx).text().diacritization.unavailable,
    )
}
