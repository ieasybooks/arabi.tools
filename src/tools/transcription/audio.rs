//! Validate upload metadata before admission and bound decoding inside a running job.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, ensure};
use serde::Deserialize;
use tafrigh::audio::SAMPLE_RATE;
use tempfile::TempPath;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use super::{Backend, EXTENSIONS, Engine};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const DECODE_TIMEOUT: Duration = Duration::from_mins(3);

pub struct CheckedAudio {
    pub(super) path: TempPath,
    needs_preflight: bool,
    pub(super) decoded_limit: Duration,
}

#[derive(Debug)]
pub(crate) struct DamagedRecording;

impl std::fmt::Display for DamagedRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("recording failed strict decoding")
    }
}

impl std::error::Error for DamagedRecording {}

#[derive(Debug)]
pub(crate) struct DecodedTooLong;

impl std::fmt::Display for DecodedTooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("decoded audio exceeds the duration limit")
    }
}

impl std::error::Error for DecodedTooLong {}

// The MP4 timeline must fit exactly. FFmpeg 6 and 7 can still emit the
// remainder of one AAC frame. Encoder delay can put its boundary anywhere.
fn aac_limit(limit: Duration, rate: u32, profile: Option<&str>) -> Duration {
    let frame: u64 = if profile.is_some_and(|p| p.starts_with("HE-AAC")) {
        2048
    } else {
        1024
    };
    let output_rate = u64::from(SAMPLE_RATE);
    let extra = ((frame - 1) * output_rate).div_ceil(u64::from(rate));
    limit + Duration::from_nanos(extra * 1_000_000_000 / output_rate)
}

impl CheckedAudio {
    /// Catch damaged MP3s before sending clips to Wit, and validate both formats
    /// before spending the sole local worker's time on recognition.
    pub(super) async fn preflight(&self, cancellation: &CancellationToken) -> anyhow::Result<()> {
        if cancellation.is_cancelled() {
            return Err(tafrigh::Error::Cancelled.into());
        }
        if !self.needs_preflight {
            return Ok(());
        }
        let mut child = tokio::process::Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-xerror", "-i"])
            .arg(&self.path)
            .args(["-vn", "-sn", "-dn", "-ac", "1", "-ar"])
            .arg(SAMPLE_RATE.to_string())
            .args(["-f", "s16le", "-"])
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        check_decode(&mut child, self.decoded_limit, cancellation).await
    }
}

async fn check_decode(
    child: &mut tokio::process::Child,
    limit: Duration,
    cancellation: &CancellationToken,
) -> anyhow::Result<()> {
    let bytes = u64::try_from(limit.as_nanos() * u128::from(SAMPLE_RATE) * 2 / 1_000_000_000)?;
    let mut pcm = child
        .stdout
        .take()
        .context("missing ffmpeg output")?
        .take(bytes + 1);
    let mut errors = child.stderr.take().context("missing ffmpeg diagnostics")?;
    let decode = async {
        // FFmpeg 6 can stop at a damaged frame with a successful exit code.
        // With -loglevel error a single diagnostic byte is enough to reject it.
        let check_errors = async {
            ensure!(errors.read(&mut [0]).await? == 0, DamagedRecording);
            Ok::<_, anyhow::Error>(())
        };
        let check_audio = async {
            let decoded = tokio::io::copy(&mut pcm, &mut tokio::io::sink()).await?;
            ensure!(decoded <= bytes, DecodedTooLong);
            Ok::<_, anyhow::Error>(decoded)
        };
        let ((), decoded) = tokio::try_join!(check_errors, check_audio)?;
        let status = child.wait().await?;
        ensure!(status.code().is_some(), "ffmpeg was interrupted");
        ensure!(status.success() && decoded > 0, DamagedRecording);
        Ok(())
    };
    let result = tokio::select! {
        biased;
        () = cancellation.cancelled() => Err(tafrigh::Error::Cancelled.into()),
        () = tokio::time::sleep(DECODE_TIMEOUT) => Err(anyhow::anyhow!("audio check timed out")),
        result = decode => result,
    };
    if result.is_err()
        && !matches!(child.try_wait(), Ok(Some(_)))
        && let Err(error) = child.kill().await
    {
        tracing::warn!(%error, "could not stop audio decoder");
    }
    result
}

/// Why an uploaded file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioProblem {
    /// The form carried no file.
    Missing,
    /// The file name does not end in an accepted extension.
    WrongType,
    /// The file is larger than [`MAX_UPLOAD_BYTES`].
    TooLarge(Engine),
    TooLong(Engine),
    InvalidModel,
    ModelUnavailable,
    /// ffprobe found no MP3 or M4A audio in the file.
    Unreadable,
}

impl Backend {
    pub(crate) async fn check_audio(&self, path: TempPath) -> Result<CheckedAudio, AudioProblem> {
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
            sample_rate: Option<String>,
            profile: Option<String>,
        }

        let output = tokio::process::Command::new("ffprobe")
            .args(["-v", "error", "-of", "json"])
            .args([
                "-show_entries",
                "format=format_name,duration:stream=codec_type,codec_name,sample_rate,profile",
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
        let stream = probe
            .streams
            .iter()
            .find(|stream| stream.codec_type.as_deref() == Some("audio"))
            .ok_or(AudioProblem::Unreadable)?;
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
        let seconds = duration
            .filter(|_| known_format)
            .ok_or(AudioProblem::Unreadable)?;
        // Older ffprobe includes MP3 encoder delay and padding (up to 192 ms at
        // 8 kHz). The MP3 preflight enforces the exact decoded sample count.
        let local = self.engine == Engine::TinyAsr;
        let padding = if local && mp3 { 0.25 } else { 0.0 };
        if seconds > self.engine.max_duration().as_secs_f64() + padding {
            return Err(AudioProblem::TooLong(self.engine));
        }
        let aac_rate = if local && !mp3 && stream.codec_name.as_deref() == Some("aac") {
            stream
                .sample_rate
                .as_deref()
                .and_then(|r| r.parse().ok())
                .filter(|r| (8000..=96000).contains(r))
        } else {
            None
        };
        Ok(CheckedAudio {
            path,
            needs_preflight: local || mp3,
            decoded_limit: aac_rate.map_or(self.max_duration, |rate| {
                aac_limit(self.max_duration, rate, stream.profile.as_deref())
            }),
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::tools::transcription::MAX_DURATION;

    #[test]
    fn aac_tail_allows_priming_within_one_resampled_frame() {
        let limit = Engine::TinyAsr.max_duration();
        // 2112 samples of priming at 48 kHz leave 960 samples of padding at 10:00.
        let lc = aac_limit(limit, 48_000, Some("LC"));
        assert!(lc >= limit + Duration::from_millis(20));
        assert!(lc < limit + Duration::from_millis(22));
        let he = aac_limit(limit, 48_000, Some("HE-AACv2"));
        assert!(he >= limit + Duration::from_millis(42));
        assert!(he < limit + Duration::from_millis(43));
        let resampled = aac_limit(limit, 44_100, Some("LC"));
        assert_eq!(resampled, limit + Duration::from_micros(23_250));
    }

    fn decoder(command: &str) -> tokio::process::Child {
        tokio::process::Command::new("sh")
            .args(["-c", command])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn successful_exit_with_partial_pcm_and_a_decode_error_is_damage() {
        let mut child = decoder("printf ab; printf 'private diagnostic' >&2");
        let err = check_decode(&mut child, MAX_DURATION, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.is::<DamagedRecording>());
        assert!(!format!("{err:#}").contains("private diagnostic"));
        assert!(child.try_wait().unwrap().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn preflight_always_reaps_a_stalled_decoder_on_shutdown_or_timeout() {
        for cancelled in [true, false] {
            let mut child = decoder("exec sleep 60");
            let stop = CancellationToken::new();
            if cancelled {
                stop.cancel();
            }
            let err = check_decode(&mut child, MAX_DURATION, &stop)
                .await
                .unwrap_err();
            if cancelled {
                assert!(matches!(
                    err.downcast_ref::<tafrigh::Error>(),
                    Some(tafrigh::Error::Cancelled)
                ));
            } else {
                assert!(err.to_string().contains("timed out"));
            }
            assert!(child.try_wait().unwrap().is_some());
        }
    }

    #[tokio::test]
    async fn an_interrupted_decoder_does_not_blame_the_recording() {
        let mut child = decoder("kill -TERM $$");
        let err = check_decode(&mut child, MAX_DURATION, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(!err.is::<DamagedRecording>());
        assert!(err.to_string().contains("interrupted"));
    }
}
