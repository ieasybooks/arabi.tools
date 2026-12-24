//! A partial Opus response followed by a WAV retry that confirms all but the last 250 ms.
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use wiremock::{Request, ResponseTemplate};

#[derive(Default)]
pub struct Unfinished {
    started: AtomicBool,
}

impl Unfinished {
    pub fn response(&self, request: &Request) -> Option<ResponseTemplate> {
        if self.started.swap(true, Ordering::SeqCst) && !request.body.starts_with(b"RIFF") {
            return None;
        }
        Some(unfinished(request))
    }
}

fn unfinished(request: &Request) -> ResponseTemplate {
    let partial = r#"{"type":"PARTIAL_TRANSCRIPTION","text":"do not publish"}"#;
    if request.body.starts_with(b"RIFF") {
        // PCM16 mono at 16 kHz, with a half-second pad on each side.
        let duration_ms = (request.body.len() - 44) / 32;
        if duration_ms > 1_250 {
            let end = duration_ms - 500 - 250;
            let prefix = json!({"type":"FINAL_TRANSCRIPTION","text":"kept",
                "speech":{"tokens":[{"token":"kept","start":500,"end":end}]}});
            return ResponseTemplate::new(200).set_body_string(format!("{prefix}\r\n{partial}"));
        }
    }
    ResponseTemplate::new(200).set_body_string(partial)
}
