//! Validate uploads before admission and check MP3 frames inside a running job.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, ensure};
use serde::Deserialize;
use tafrigh::audio::SAMPLE_RATE;
use tempfile::TempPath;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use super::{EXTENSIONS, MAX_DURATION};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const DECODE_TIMEOUT: Duration = Duration::from_mins(3);

pub struct CheckedAudio {
    pub(super) path: TempPath,
    mp3: bool,
}

#[derive(Debug)]
pub(crate) struct DamagedRecording;

impl std::fmt::Display for DamagedRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("recording failed strict decoding")
    }
}

impl std::error::Error for DamagedRecording {}

impl CheckedAudio {
    /// A metadata probe can succeed despite a broken MP3 frame much later in the file.
    /// Finish this pass before the first Wit upload. Never drop frames or shift speech.
    pub(super) async fn preflight(
        &self,
        limit: Duration,
        cancellation: &CancellationToken,
    ) -> anyhow::Result<()> {
        if !self.mp3 {
            return Ok(());
        }
        let mut child = tokio::process::Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-xerror", "-i"])
            .arg(&self.path)
            .args(["-vn", "-sn", "-dn", "-ac", "1", "-ar"])
            .arg(SAMPLE_RATE.to_string())
            .args(["-f", "s16le", "-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let bytes = u64::try_from(limit.as_nanos() * u128::from(SAMPLE_RATE) * 2 / 1_000_000_000)?;
        let mut pcm = child
            .stdout
            .take()
            .context("missing ffmpeg output")?
            .take(bytes + 1);
        let decode = async {
            let decoded = tokio::io::copy(&mut pcm, &mut tokio::io::sink()).await?;
            ensure!(
                decoded <= bytes,
                "decoded audio exceeds the {limit:?} duration limit"
            );
            ensure!(
                child.wait().await?.success() && decoded > 0,
                DamagedRecording
            );
            Ok(())
        };
        let result = tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(tafrigh::Error::Cancelled.into()),
            () = tokio::time::sleep(DECODE_TIMEOUT) => Err(anyhow::anyhow!("MP3 check timed out")),
            result = decode => result,
        };
        if result.is_err() && child.try_wait()?.is_none() {
            child.kill().await?;
        }
        result
    }
}

/// Why an uploaded file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioProblem {
    /// The form carried no file.
    Missing,
    /// The file name does not end in an accepted extension.
    WrongType,
    /// The file is larger than [`MAX_UPLOAD_BYTES`].
    TooLarge,
    /// The recording is longer than [`MAX_DURATION`].
    TooLong,
    /// ffprobe found no MP3 or M4A audio in the file.
    Unreadable,
}

/// Checks with ffprobe that `path` holds MP3 or M4A audio no longer than [`MAX_DURATION`].
pub async fn check_audio(path: TempPath) -> Result<CheckedAudio, AudioProblem> {
    #[derive(Deserialize)]
    struct Probe {
        format: Format,
        #[serde(default)]
        streams: Vec<Stream>,
    }
    #[derive(Deserialize)]
    struct Format {
        format_name: String,
        duration: Option<String>,
    }
    #[derive(Deserialize)]
    struct Stream {
        codec_type: Option<String>,
        codec_name: Option<String>,
    }

    let output = tokio::process::Command::new("ffprobe")
        .args(["-v", "error", "-of", "json"])
        .args([
            "-show_entries",
            "format=format_name,duration:stream=codec_type,codec_name",
        ])
        .arg(&path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(PROBE_TIMEOUT, output)
        .await
        .ok()
        .and_then(Result::ok)
        .filter(|output| output.status.success())
        .ok_or(AudioProblem::Unreadable)?;
    let probe: Probe =
        serde_json::from_slice(&output.stdout).map_err(|_| AudioProblem::Unreadable)?;
    let known_format = probe
        .format
        .format_name
        .split(',')
        .any(|name| EXTENSIONS.contains(&name));
    let has_audio = probe
        .streams
        .iter()
        .any(|stream| stream.codec_type.as_deref() == Some("audio"));
    let mp3 = probe
        .format
        .format_name
        .split(',')
        .any(|name| name == "mp3")
        || probe
            .streams
            .iter()
            .any(|stream| stream.codec_name.as_deref() == Some("mp3"));
    let duration = probe
        .format
        .duration
        .and_then(|duration| duration.parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    match duration {
        Some(seconds) if known_format && has_audio => {
            if seconds > MAX_DURATION.as_secs_f64() {
                Err(AudioProblem::TooLong)
            } else {
                Ok(CheckedAudio { path, mp3 })
            }
        }
        _ => Err(AudioProblem::Unreadable),
    }
}
