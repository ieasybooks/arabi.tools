//! A health check for the container runtime.

use topcoat::context::Cx;
use topcoat::{Result, router::route};

#[route(GET)]
async fn health(cx: &Cx) -> Result<&'static str> {
    Ok("ok")
}
