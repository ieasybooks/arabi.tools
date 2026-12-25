//! Quality limits and locale-specific reader, text and subtitle output.
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use tafrigh::Segment;
use tafrigh::output::{BuiltinFormat, OutputWriter};

use super::Engine;
use crate::i18n::Locale;

pub struct Transcript {
    pub(crate) engine: Engine,
    ar: Arc<RenderedTranscript>,
    en: Arc<RenderedTranscript>,
}

impl Transcript {
    pub(crate) fn localized(&self, locale: Locale) -> Arc<RenderedTranscript> {
        Arc::clone(match locale {
            Locale::Ar => &self.ar,
            Locale::En => &self.en,
        })
    }

    pub(super) fn finish(
        name: &str,
        engine: Engine,
        language: &str,
        result: tafrigh::Transcription,
    ) -> anyhow::Result<Self> {
        if result.gaps.is_empty() {
            let shared = Arc::new(render(name, language, &result.segments, &[])?);
            return Ok(Self {
                engine,
                ar: Arc::clone(&shared),
                en: shared,
            });
        }
        ensure!(
            result.segments.iter().any(|s| !s.text.trim().is_empty()),
            "no confirmed speech after unfinished responses"
        );
        ensure!(
            result.unresolved_duration * 5 <= result.speech_duration,
            "more than 20% of detected speech unresolved"
        );
        let mut ranges: Vec<(f64, f64)> = Vec::new();
        for gap in result.gaps {
            ensure!(
                gap.start >= 0.0 && gap.end.is_finite() && gap.end > gap.start,
                "invalid gap bounds"
            );
            // Match SRT's nearest millisecond before rounding the visible label
            // outwards. A shorter interval still needs one visible subtitle tick.
            let start_ms = (gap.start * 1000.0).round();
            let end_ms = (gap.end * 1000.0).round().max(start_ms + 1.);
            let (start, end) = (start_ms / 1000.0, end_ms / 1000.0);
            if let Some((_, previous_end)) = ranges.last_mut()
                && start <= *previous_end
            {
                *previous_end = previous_end.max(end);
            } else {
                ranges.push((start, end));
            }
        }

        // Keep the same ordered segments for both languages. The service can
        // serve a reopened job in a different locale from the upload.
        let mut ordered = Vec::with_capacity(result.segments.len() + ranges.len());
        let mut confirmed = result
            .segments
            .into_iter()
            .filter(|s| !s.text.trim().is_empty())
            .peekable();
        let mut markers = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            while let Some(segment) = confirmed.next_if(|s| s.start < start) {
                ordered.push(segment);
            }
            markers.push(ordered.len());
            ordered.push(Segment::new(start, end, ""));
        }
        ordered.extend(confirmed);
        let mut localized = |locale: Locale| -> anyhow::Result<_> {
            for &index in &markers {
                let gap = &mut ordered[index];
                gap.text =
                    locale.transcription_gap(&clock(gap.start.floor())?, &clock(gap.end.ceil())?);
            }
            render(name, language, &ordered, &markers).map(Arc::new)
        };
        Ok(Self {
            engine,
            ar: localized(Locale::Ar)?,
            en: localized(Locale::En)?,
        })
    }
}

fn clock(seconds: f64) -> anyhow::Result<String> {
    let time = Duration::try_from_secs_f64(seconds)?.as_secs();
    let minutes = time / 60 % 60;
    let seconds = time % 60;
    Ok(if time >= 3600 {
        format!("{}:{minutes:02}:{seconds:02}", time / 3600)
    } else {
        format!("{minutes:02}:{seconds:02}")
    })
}

pub struct RenderedTranscript {
    /// Name for downloaded files, without an extension.
    pub name: String,
    /// Code of the language it is in, e.g. `ar`.
    pub language: String,
    /// Plain text, one segment per line.
    pub text: String,
    /// SRT subtitles.
    pub srt: String,
    /// The subtitles' cues, in order.
    pub cues: Vec<Cue>,
}

impl RenderedTranscript {
    pub fn is_partial(&self) -> bool {
        self.cues.iter().any(|cue| cue.gap)
    }
}

/// One cue of the SRT subtitles: when it is said, and what.
pub struct Cue {
    pub gap: bool,
    /// SRT timestamps, such as `00:01:02,500`.
    pub start: String,
    pub end: String,
    pub text: String,
}

/// Writes the transcript files the site offers and reads them back.
fn render(
    name: &str,
    language: &str,
    segments: &[Segment],
    markers: &[usize],
) -> anyhow::Result<RenderedTranscript> {
    let dir = tempfile::tempdir()?;
    // Marked intervals must retain their own cue and exact source boundaries.
    let written = OutputWriter::new()
        .min_words(usize::from(markers.is_empty()))
        .formats([BuiltinFormat::Txt, BuiltinFormat::Srt])
        .write(dir.path(), "transcript", segments)?;
    let [text, srt] = written.files.as_slice() else {
        bail!("expected a text and an SRT file, got {:?}", written.files);
    };
    let srt = std::fs::read_to_string(srt)?;
    let mut cues = cues(&srt, &written.segments)?;
    for &index in markers {
        let cue = cues.get_mut(index).context("missing gap marker")?;
        ensure!(
            cue.text == segments[index].text,
            "gap marker moved during subtitle compaction"
        );
        cue.gap = true;
    }
    Ok(RenderedTranscript {
        name: name.to_owned(),
        language: language.to_owned(),
        text: std::fs::read_to_string(text)?,
        cues,
        srt,
    })
}

/// Use tafrigh's exact SRT times and its compacted segments as cue boundaries.
/// Blank lines in a recognized utterance are part of that cue.
fn cues(mut srt: &str, segments: &[Segment]) -> anyhow::Result<Vec<Cue>> {
    let mut cues = Vec::with_capacity(segments.len());
    for segment in segments {
        let (_, block) = srt.split_once('\n').context("missing SRT cue number")?;
        let (times, body) = block.split_once('\n').context("missing SRT cue times")?;
        let (start, end) = times.split_once(" --> ").context("invalid SRT cue times")?;
        let text = segment.text.trim();
        srt = body
            .strip_prefix(text)
            .and_then(|rest| rest.strip_prefix("\n\n"))
            .context("SRT cue differs from its transcript segment")?;
        cues.push(Cue {
            gap: false,
            start: start.to_owned(),
            end: end.to_owned(),
            text: text
                .lines()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        });
    }
    ensure!(srt.is_empty(), "unexpected extra SRT cues");
    Ok(cues)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_match_the_srt_file() -> anyhow::Result<()> {
        let segments = [
            Segment::new(0.5, 2.25, "اللغة العربية من أوسع اللغات مفردات"),
            Segment::new(2.25, 3.0, ""),
            Segment::new(61.0, 3725.125, "وقد حفظت لنا كتب التراث كثيرا من شواهدها"),
        ];
        let transcript = render("lesson", "ar", &segments, &[])?;
        assert_eq!(
            transcript.cues.len(),
            transcript.srt.matches(" --> ").count()
        );
        for (number, cue) in (1..).zip(&transcript.cues) {
            let block = format!("{number}\n{} --> {}\n{}\n", cue.start, cue.end, cue.text);
            assert!(
                transcript.srt.contains(&block),
                "{block:?} in {:?}",
                transcript.srt
            );
        }
        let last = transcript.cues.last().unwrap();
        assert_eq!(last.end, "01:02:05,125");
        assert_eq!(last.text, "وقد حفظت لنا كتب التراث كثيرا من شواهدها");
        Ok(())
    }

    #[test]
    fn cues_preserve_words_after_blank_lines_inside_a_single_utterance() -> anyhow::Result<()> {
        let segments = [
            Segment::new(0.25, 1.5, "أولاً\n\nثم\nثانياً"),
            Segment::new(1.5, 2.0, "أخيراً"),
        ];
        let transcript = render("lesson", "ar", &segments, &[])?;
        assert_eq!(transcript.text, "أولاً\n\nثم\nثانياً\nأخيراً\n");
        assert!(transcript.srt.contains("أولاً\n\nثم\nثانياً\n\n2\n"));
        assert_eq!(transcript.cues.len(), 2);
        assert_eq!(transcript.cues[0].text, "أولاً ثم ثانياً");
        assert_eq!(transcript.cues[1].start, "00:00:01,500");
        assert_eq!(transcript.cues[1].text, "أخيراً");
        Ok(())
    }

    #[test]
    fn exactly_twenty_percent_missing_is_allowed_with_confirmed_speech() -> anyhow::Result<()> {
        let finish = |missing, segments| {
            Transcript::finish(
                "lesson",
                Engine::Wit,
                "ar",
                tafrigh::Transcription {
                    speech_duration: Duration::from_secs(15),
                    unresolved_duration: missing,
                    gaps: vec![
                        tafrigh::RecognitionGap {
                            index: 1,
                            start: 62.0,
                            end: 63.0,
                            resend: false,
                        },
                        tafrigh::RecognitionGap {
                            index: 1,
                            start: 63.0,
                            end: 65.0,
                            resend: false,
                        },
                    ],
                    segments,
                },
            )
        };
        let words = vec![
            Segment::new(50.0, 61.5, "confirmed"),
            Segment::new(61.5, 62.0, "  "),
        ];
        assert!(finish(Duration::from_millis(3001), words.clone()).is_err());
        assert!(finish(Duration::from_secs(3), vec![]).is_err());
        let transcript = finish(Duration::from_secs(3), words)?;
        for (locale, marker) in [
            (Locale::Ar, "[لم يُفرّغ 01:02–01:05]"),
            (Locale::En, "[Untranscribed 01:02–01:05]"),
        ] {
            let result = transcript.localized(locale);
            assert_eq!(result.text, format!("confirmed\n{marker}\n"));
            assert_eq!(result.cues.len(), 2);
            assert!(result.cues[1].gap && result.is_partial());
            assert_eq!(result.cues[1].text, marker);
            assert!(
                result
                    .srt
                    .contains(&format!("00:01:02,000 --> 00:01:05,000\n{marker}"))
            );
        }
        Ok(())
    }

    #[test]
    fn gap_labels_match_subtitle_rounding_and_remain_visible_at_hour_boundaries()
    -> anyhow::Result<()> {
        let gap = |start, end| tafrigh::RecognitionGap {
            index: 1,
            start,
            end,
            resend: true,
        };
        let result = Transcript::finish(
            "lesson",
            Engine::Wit,
            "ar",
            tafrigh::Transcription {
                speech_duration: Duration::from_secs(60),
                unresolved_duration: Duration::from_secs(5),
                gaps: vec![
                    gap(59.999_625, 62.000_25),
                    gap(3599.75, 3600.25),
                    gap(3_725., 3_725.000_25),
                ],
                segments: vec![
                    Segment::new(63., 64., "middle"),
                    Segment::new(3601., 3725., "end"),
                ],
            },
        )?
        .localized(Locale::En);
        assert_eq!(result.cues.len(), 5);
        assert_eq!(result.cues[0].text, "[Untranscribed 01:00–01:02]");
        assert_eq!(result.cues[2].text, "[Untranscribed 59:59–1:00:01]");
        assert_eq!(result.cues[4].text, "[Untranscribed 1:02:05–1:02:06]");
        assert_eq!(result.cues[4].start, "01:02:05,000");
        assert_eq!(result.cues[4].end, "01:02:05,001");
        Ok(())
    }
}
