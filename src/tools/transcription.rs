//! Audio transcription with Wit, through tafrigh.

mod audio;
mod output;

pub use output::{Cue, RenderedTranscript, Transcript};

pub(crate) use audio::DamagedRecording;
pub use audio::{AudioProblem, CheckedAudio, check_audio};

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, bail};
use tafrigh::audio::Decoder;
use tafrigh::segment::silero::{SileroConfig, SileroSegmenter};
use tafrigh::segment::{SegmentationSession, Segmenter};
use tafrigh::{ChunkOptions, ChunkedTranscriber, TranscribeEvent};
use tafrigh_wit::{WitConfig, WitRecognizer};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::queue::{Queue, Rejection, Slots, Upload};

pub use super::{KEEP_FINISHED, MAX_UPLOAD_BYTES, limits};

/// Longest recording accepted.
pub const MAX_DURATION: Duration = Duration::from_hours(3);
/// File extensions accepted, lowercase.
pub const EXTENSIONS: [&str; 2] = ["mp3", "m4a"];

/// The transcription tool: its languages and its job queue. Clones share both.
#[derive(Clone)]
pub struct Transcription {
    pub queue: Queue<Transcript>,
    languages: Arc<[Language]>,
}

/// A language that recordings can be transcribed in.
#[derive(Clone)]
pub struct Language {
    /// Wit's language code, e.g. `ar`.
    pub code: String,
    segmenter: Arc<dyn Segmenter>,
    recognizer: Arc<WitRecognizer>,
    max_duration: Duration,
}

impl Transcription {
    /// Sets up one transcriber per language, checking with Wit that each language's tokens
    /// belong to apps of that language. Jobs run in the shared `slots`.
    pub async fn new(languages: Vec<(String, WitConfig)>, slots: &Slots) -> anyhow::Result<Self> {
        Self::new_with_max_duration(languages, MAX_DURATION, slots).await
    }

    /// Sets up transcribers with a custom decoded-audio limit. The upfront metadata check
    /// still uses [`MAX_DURATION`].
    pub async fn new_with_max_duration(
        languages: Vec<(String, WitConfig)>,
        max_duration: Duration,
        slots: &Slots,
    ) -> anyhow::Result<Self> {
        Decoder::default()
            .check()
            .await
            .context("ffmpeg is required")?;
        let segmenter = Arc::new(SileroSegmenter::new(SileroConfig {
            // Keep the site's existing speech boundaries across Tafrigh's default change.
            threshold: 0.5,
            ..SileroConfig::default()
        })?);
        let mut configured = Vec::new();
        for (code, wit) in languages {
            let recognizer = WitRecognizer::new(wit)
                .await
                .with_context(|| format!("setting up Wit for `{code}`"))?;
            if !recognizer.language().eq_ignore_ascii_case(&code) {
                bail!(
                    "the Wit tokens for `{code}` belong to `{}` apps",
                    recognizer.language()
                );
            }
            let language = Language {
                code,
                segmenter: segmenter.clone(),
                recognizer: Arc::new(recognizer),
                max_duration,
            };
            // Check Wit's audio limit against the chunk and padding sizes at startup.
            language.recording()?;
            configured.push(language);
        }
        Ok(Self {
            queue: Queue::new(limits(), slots).with_tool("transcription"),
            languages: configured.into(),
        })
    }

    /// Configured languages, the default first.
    pub fn languages(&self) -> &[Language] {
        &self.languages
    }

    /// The language with `code`, or the default one when `code` is `None`.
    pub fn language(&self, code: Option<&str>) -> Option<&Language> {
        match code {
            Some(code) => self.languages.iter().find(|language| language.code == code),
            None => self.languages.first(),
        }
    }
}

// Tafrigh holds its segmenter for the lifetime of the blocking producer, including
// startup and decoder cleanup. Its last receiver drops once that work has stopped.
struct RecordingSegmenter {
    inner: Arc<dyn Segmenter>,
    _producer: watch::Receiver<()>,
}

impl Segmenter for RecordingSegmenter {
    fn begin(&self) -> tafrigh::Result<Box<dyn SegmentationSession>> {
        self.inner.begin()
    }
}

impl Language {
    fn recording(&self) -> tafrigh::Result<(ChunkedTranscriber, watch::Sender<()>)> {
        let (producer, guard) = watch::channel(());
        let segmenter = RecordingSegmenter {
            inner: Arc::clone(&self.segmenter),
            _producer: guard,
        };
        let options = ChunkOptions {
            resend_gaps: Some(Duration::from_secs(1)),
            ..ChunkOptions::default()
        };
        let transcriber =
            ChunkedTranscriber::new(segmenter, Arc::clone(&self.recognizer), options)?;
        Ok((transcriber, producer))
    }

    /// Queues `audio` for transcription in this language. The file is deleted as soon as the job
    /// ends, however it ends.
    pub fn submit(
        &self,
        upload: Upload<Transcript>,
        audio: CheckedAudio,
        name: String,
    ) -> Result<(), Rejection> {
        let language = self.clone();
        let job = upload.id().clone();
        upload.with_engine(self.code.as_str()).submit_cancellable(
            move |progress, cancellation| async move {
                let max_duration = language.max_duration;
                audio.preflight(max_duration, &cancellation).await?;
                let (transcriber, producer) = language.recording()?;
                let tracker = Mutex::new(Tracker::default());
                let stop = CancellationToken::new();
                let report = |event: TranscribeEvent| {
                    let mut tracker = tracker.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(percent) = tracker.record(&event, max_duration, &stop) {
                        progress.set(percent);
                    }
                };
                let result = tokio::select! {
                    biased;
                    () = cancellation.cancelled() => Err(tafrigh::Error::Cancelled),
                    () = stop.cancelled() => Err(tafrigh::Error::Cancelled),
                    result = transcriber.transcribe_with_gaps(&audio.path, &report) => result,
                };
                // Dropping the transcription future stops Wit requests and closes the
                // chunk channel. Do not release the file or slot until the producer exits.
                drop(transcriber);
                producer.closed().await;
                // A cutoff can arrive in the same poll as the final result.
                if let Some(error) = tracker
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner)
                    .cutoff
                {
                    return Err(error);
                }
                drop(audio);
                let result = result.map_err(transcription_error)?;
                tracing::info!(
                    job = %job, gaps = result.gaps.len(),
                    speech_ms = result.speech_duration.as_millis(),
                    unresolved_ms = result.unresolved_duration.as_millis(),
                    "transcription coverage"
                );
                tokio::task::spawn_blocking(move || {
                    Transcript::finish(&name, &language.code, result)
                })
                .await?
            },
        )
    }
}

// Queue failures are logged with their full error chain. Wit status bodies and
// decoder diagnostics can include user data, so keep only the failure category.
fn transcription_error(error: tafrigh::Error) -> anyhow::Error {
    match error {
        tafrigh::Error::Decode { .. } => DamagedRecording.into(),
        tafrigh::Error::Recognition { index, source, .. } => {
            use tafrigh_wit::WitError;
            let reason = match source.downcast_ref::<WitError>() {
                Some(WitError::Status { status, .. }) => format!("HTTP {status}"),
                Some(WitError::InvalidResponse(_)) => "invalid response".into(),
                Some(WitError::Request(err)) if err.is_timeout() => "timeout".into(),
                Some(WitError::Request(_)) => "transport error".into(),
                Some(WitError::Api { .. }) => "API error".into(),
                Some(WitError::Encode(_)) => "audio encoding error".into(),
                _ => "recognition error".into(),
            };
            anyhow::anyhow!("Wit chunk #{index} failed with {reason}")
        }
        other => other.into(),
    }
}

#[derive(Debug, Default)]
struct FailedChunks {
    unresolved: HashSet<usize>,
    failed: HashSet<usize>,
}

impl FailedChunks {
    fn record(&mut self, event: &TranscribeEvent) -> bool {
        match *event {
            TranscribeEvent::Unresolved(gap) if !gap.resend => {
                self.unresolved.insert(gap.index);
            }
            TranscribeEvent::ChunkRecognized { index, empty, .. }
                if self.unresolved.remove(&index) && empty =>
            {
                self.failed.insert(index);
                // Completion order differs from source order when requests overlap.
                return (index.saturating_sub(2)..=index)
                    .any(|first| (first..first + 3).all(|i| self.failed.contains(&i)));
            }
            _ => {}
        }
        false
    }
}

/// Whether `file_name` ends in one of the accepted [`EXTENSIONS`].
pub fn has_accepted_extension(file_name: &str) -> bool {
    super::accepted_extension(file_name, &EXTENSIONS).is_some()
}

/// The name for a downloaded transcript, cleaned of characters that do not belong in file names.
pub fn download_name(file_name: &str) -> String {
    super::download_name(file_name, "transcript")
}

fn exceeds_duration_limit(event: &TranscribeEvent, max_duration: Duration) -> bool {
    matches!(event, TranscribeEvent::Decoded { seconds } if *seconds > max_duration.as_secs_f64())
}

/// Estimates a transcription's progress from tafrigh's events.
#[derive(Debug, Default)]
struct Tracker {
    failures: FailedChunks,
    cutoff: Option<anyhow::Error>,
    duration: Option<f64>,
    decoded: f64,
    queued: usize,
    recognized: usize,
    chunks: Option<usize>,
    percent: u8,
}

impl Tracker {
    fn record(
        &mut self,
        event: &TranscribeEvent,
        limit: Duration,
        stop: &CancellationToken,
    ) -> Option<u8> {
        if self.cutoff.is_some() {
            return None;
        }
        self.cutoff = if exceeds_duration_limit(event, limit) {
            Some(anyhow::anyhow!(
                "decoded audio exceeds the {limit:?} duration limit"
            ))
        } else if self.failures.record(event) {
            Some(anyhow::anyhow!("three consecutive chunks failed"))
        } else {
            return self.update(event);
        };
        stop.cancel();
        None
    }

    /// Takes in `event`; returns the new percentage when the estimate went up.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    fn update(&mut self, event: &TranscribeEvent) -> Option<u8> {
        match *event {
            TranscribeEvent::Started { duration } => self.duration = duration,
            TranscribeEvent::Decoded { seconds } => self.decoded = seconds,
            TranscribeEvent::ChunkQueued { .. } => self.queued += 1,
            TranscribeEvent::ChunkRecognized { .. } | TranscribeEvent::ChunkSkipped { .. } => {
                self.recognized += 1;
            }
            TranscribeEvent::Segmented { chunks } => self.chunks = Some(chunks),
            _ => {}
        }
        let total = match (self.chunks, self.duration) {
            (Some(chunks), _) => chunks as f64,
            // Until decoding ends, expect speech to continue at the rate found so far.
            (None, Some(duration)) if self.decoded > 0.0 => {
                self.queued as f64 * duration / self.decoded
            }
            _ => return None,
        };
        if total < 1.0 {
            return None;
        }
        // 100 means the transcript is ready, which only the finished job shows.
        let percent = (self.recognized as f64 / total * 100.0).min(99.0) as u8;
        (percent > self.percent).then(|| {
            self.percent = percent;
            percent
        })
    }
}

#[cfg(test)]
mod tests {
    use tafrigh::segment::SpeechSpan;
    use tokio::sync::oneshot;

    use super::*;

    #[derive(Clone, Copy)]
    enum Stop {
        Shutdown,
        DurationCutoff,
    }

    struct Gate {
        entered: oneshot::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    }

    impl Gate {
        fn block(self) {
            self.entered.send(()).unwrap();
            self.resume.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    }

    // Hold tafrigh's blocking producer during startup or after its first decoded event.
    struct GatedSegmenter {
        gate: Mutex<Option<Gate>>,
        stop: Stop,
    }

    impl Segmenter for GatedSegmenter {
        fn begin(&self) -> tafrigh::Result<Box<dyn SegmentationSession>> {
            let gate = self.gate.lock().unwrap().take().unwrap();
            if matches!(self.stop, Stop::Shutdown) {
                gate.block();
                return Err(tafrigh::Error::Cancelled);
            }
            Ok(Box::new(GatedSession {
                gate: Some(gate),
                first: true,
            }))
        }
    }

    struct GatedSession {
        gate: Option<Gate>,
        first: bool,
    }

    impl SegmentationSession for GatedSession {
        fn push(&mut self, _: &[f32], _: &mut Vec<SpeechSpan>) -> tafrigh::Result<()> {
            if self.first {
                self.first = false;
                return Ok(());
            }
            self.gate.take().unwrap().block();
            Err(tafrigh::Error::Cancelled)
        }

        fn finish(&mut self, _: &mut Vec<SpeechSpan>) -> tafrigh::Result<()> {
            Ok(())
        }

        fn retain_from(&self) -> usize {
            0
        }
    }

    #[tokio::test]
    async fn shutdown_waits_for_native_transcription() -> anyhow::Result<()> {
        verify_native_drain(Stop::Shutdown).await
    }

    #[tokio::test]
    async fn duration_cutoff_waits_for_native_transcription() -> anyhow::Result<()> {
        verify_native_drain(Stop::DurationCutoff).await
    }

    async fn verify_native_drain(stop: Stop) -> anyhow::Result<()> {
        let (entered, started) = oneshot::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let segmenter = GatedSegmenter {
            gate: Mutex::new(Some(Gate { entered, resume })),
            stop,
        };
        let mut config = WitConfig::new(["test"]);
        config.audio_format = tafrigh_wit::AudioFormat::Wav;
        config.language = Some("ar".into());
        let recognizer = WitRecognizer::new(config).await?;
        let language = Language {
            code: "ar".into(),
            segmenter: Arc::new(segmenter),
            recognizer: Arc::new(recognizer),
            max_duration: Duration::ZERO,
        };
        let queue = Queue::new(limits(), &Slots::new(1));
        let id = queue.reserve(None, None).unwrap();
        let mut watch = queue.watch(&id).unwrap();
        let audio = tempfile::NamedTempFile::new()?.into_temp_path();
        std::fs::copy("tests/fixtures/speech.m4a", &audio)?;
        let original = audio.to_path_buf();
        let audio = check_audio(audio).await.unwrap();
        language
            .submit(queue.begin_upload(&id).unwrap(), audio, "recording".into())
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), started).await??;

        let early_finish = tokio::time::timeout(Duration::from_millis(200), async {
            if matches!(stop, Stop::Shutdown) {
                queue.shutdown(Duration::ZERO).await;
            } else {
                while !watch.status().is_finished() {
                    assert!(watch.changed().await);
                }
            }
        })
        .await
        .is_ok();
        let retained_input = original.exists();
        release.send(())?;
        tokio::time::timeout(
            Duration::from_secs(5),
            queue.shutdown(Duration::from_secs(3)),
        )
        .await?;

        assert!(
            !early_finish,
            "queue finished while the producer was blocked"
        );
        assert!(
            retained_input,
            "input deleted while the producer was blocked"
        );
        assert!(!original.exists(), "input leaked after shutdown");
        if matches!(stop, Stop::DurationCutoff) {
            let failure = queue.failure(&id).unwrap();
            assert!(failure.to_string().contains("duration limit"), "{failure}");
        }
        Ok(())
    }

    #[test]
    fn only_decoded_audio_past_the_limit_triggers_the_cutoff() {
        for limit in [Duration::from_secs(2), MAX_DURATION] {
            let seconds = limit.as_secs_f64();
            assert!(!exceeds_duration_limit(
                &TranscribeEvent::Started {
                    duration: Some(seconds + 1.0),
                },
                limit,
            ));
            for decoded in [seconds - 0.001, seconds] {
                assert!(!exceeds_duration_limit(
                    &TranscribeEvent::Decoded { seconds: decoded },
                    limit,
                ));
            }
            assert!(exceeds_duration_limit(
                &TranscribeEvent::Decoded {
                    seconds: seconds + 0.001,
                },
                limit,
            ));
        }
    }

    #[test]
    fn accepts_mp3_and_m4a_names() {
        assert!(has_accepted_extension("lesson.mp3"));
        assert!(has_accepted_extension("درس.M4A"));
        assert!(!has_accepted_extension("lesson.wav"));
        assert!(!has_accepted_extension("mp3"));
    }

    #[test]
    fn cleans_download_names() {
        assert_eq!(download_name("درس الفقه.mp3"), "درس الفقه");
        assert_eq!(download_name("a\"b/c.m4a"), "c");
        assert_eq!(download_name("we\"ird:name.mp3"), "weirdname");
        assert_eq!(download_name("  .m4a"), "transcript");
    }

    #[test]
    fn progress_rises_with_recognized_chunks() {
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.update(&TranscribeEvent::Started {
                duration: Some(100.0)
            }),
            None
        );
        tracker.update(&TranscribeEvent::Decoded { seconds: 50.0 });
        for index in 0..5 {
            tracker.update(&TranscribeEvent::ChunkQueued {
                index,
                start: 0.0,
                end: 1.0,
            });
        }
        // 5 chunks in the first half suggest 10 in total; 1 recognized is 10%.
        let recognized = TranscribeEvent::ChunkRecognized {
            index: 0,
            start: 0.0,
            end: 1.0,
            empty: false,
        };
        assert_eq!(tracker.update(&recognized), Some(10));
        tracker.update(&TranscribeEvent::Segmented { chunks: 4 });
        assert_eq!(tracker.update(&recognized), Some(50));
        for _ in 0..3 {
            tracker.update(&recognized);
        }
        assert_eq!(tracker.percent, 99, "100 is kept for the finished job");
    }

    #[test]
    fn only_three_adjacent_wholly_failed_originals_stop_the_job() {
        let mut chunks = FailedChunks::default();
        let mut finish = |index: usize, missing: bool, empty: bool, resend: bool| {
            let start = f64::from(u32::try_from(index).unwrap());
            let end = start + 1.0;
            if resend {
                assert!(!chunks.record(&TranscribeEvent::ChunkRecognized {
                    index,
                    start,
                    end,
                    empty
                }));
            }
            if missing {
                assert!(
                    !chunks.record(&TranscribeEvent::Unresolved(tafrigh::RecognitionGap {
                        index,
                        start,
                        end,
                        resend
                    }))
                );
            }
            !resend
                && chunks.record(&TranscribeEvent::ChunkRecognized {
                    index,
                    start,
                    end,
                    empty,
                })
        };
        assert!(!finish(0, true, true, false));
        assert!(!finish(1, true, false, false));
        assert!(!finish(2, true, true, false));
        assert!(!finish(3, false, true, false));
        assert!(!finish(4, true, true, false));
        assert!(!finish(5, true, true, true));
        assert!(!finish(6, true, true, false));
        assert!(!finish(8, true, true, false));
        assert!(finish(7, true, true, false));
    }

    #[test]
    fn wit_response_bodies_do_not_reach_the_job_log() {
        use tafrigh_wit::WitError;
        let diagnostic = "private diagnostic";
        for (error, expected) in [
            (
                WitError::Status {
                    status: 403,
                    body: diagnostic.into(),
                    retry_after: None,
                },
                "HTTP 403",
            ),
            (
                WitError::Api {
                    code: diagnostic.into(),
                    message: diagnostic.into(),
                },
                "API error",
            ),
            (
                WitError::InvalidResponse(diagnostic.into()),
                "invalid response",
            ),
            (WitError::Encode(diagnostic.into()), "audio encoding error"),
        ] {
            let error = transcription_error(tafrigh::Error::Recognition {
                index: 4,
                start: 0.0,
                end: 1.0,
                source: Box::new(error),
            });
            assert_eq!(
                format!("{error:#}"),
                format!("Wit chunk #4 failed with {expected}")
            );
        }
        let error = transcription_error(tafrigh::Error::Decode {
            path: diagnostic.into(),
            message: diagnostic.into(),
        });
        assert!(error.is::<DamagedRecording>());
        assert!(!format!("{error:#}").contains(diagnostic));
    }
}
