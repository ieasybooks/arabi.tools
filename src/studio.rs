//! Shared presentation for the three tools. Only checked-in illustrations are rendered inline.
use topcoat::{
    Result,
    asset::{Asset, asset},
    context::Cx,
    icon::icon,
    router::href,
    view::{Unescaped, View, component, view},
};

use crate::{
    app::{diacritize, ocr, transcribe},
    i18n::{Locale, ToolText},
    icons,
    tools::{
        diacritization::MAX_TEXT_CHARACTERS, ocr::Engine, transcription::Engine as AudioEngine,
    },
};

pub const RECORDING: Asset = asset!("./app/samples/fajr.mp3");
pub const PAGE: Asset = asset!("./app/samples/fajr.pdf");
pub const DOCUMENT: Asset = asset!("./app/samples/fajr.docx");
pub const STORY: &str = include_str!("app/samples/fajr.txt");
pub const SHAKKELHA: &str = include_str!("app/samples/shakkelha.txt");
pub const CATT: &str = include_str!("app/samples/catt.txt");
pub const TRANSCRIPT: &str = include_str!("app/samples/transcript.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Audio,
    Scan,
    Vowels,
}

impl Tool {
    pub const ALL: [Self; 3] = [Self::Audio, Self::Scan, Self::Vowels];

    pub fn labels(self, locale: Locale) -> &'static ToolText {
        let desk = &locale.text().desk;
        match self {
            Self::Audio => &desk.audio,
            Self::Scan => &desk.scan,
            Self::Vowels => &desk.vowels,
        }
    }

    pub fn url(self, cx: &Cx) -> String {
        match self {
            Self::Audio => href!(transcribe::page).resolve(cx),
            Self::Scan => href!(ocr::page).resolve(cx),
            Self::Vowels => href!(diacritize::page).resolve(cx),
        }
    }

    fn example(self, cx: &Cx) -> String {
        match self {
            Self::Audio => href!(transcribe::sample).resolve(cx),
            Self::Scan => href!(ocr::sample).resolve(cx),
            Self::Vowels => href!(diacritize::sample).resolve(cx),
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Audio => "transcribe",
            Self::Scan => "ocr",
            Self::Vowels => "diacritize",
        }
    }

    pub fn icon(self) -> Unescaped<&'static str> {
        Unescaped::new_unchecked(match self {
            Self::Audio => include_str!("app/samples/transcribe-icon.svg"),
            Self::Scan => include_str!("app/samples/ocr-icon.svg"),
            Self::Vowels => include_str!("app/samples/diacritize-icon.svg"),
        })
    }

    fn miniature(self) -> Unescaped<&'static str> {
        Unescaped::new_unchecked(match self {
            Self::Audio => include_str!("app/samples/transcribe-mini.svg"),
            Self::Scan => include_str!("app/samples/ocr-mini.svg"),
            Self::Vowels => include_str!("app/samples/diacritize-mini.svg"),
        })
    }
}

#[component]
pub async fn heading(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let labels = tool.labels(locale);
    Ok(view! {
        <div class="intro">
            <p class="eyeline">(locale.text().free)</p>
            <h1>(labels.heading)</h1>
            <p class="sub">(labels.sub)</p>
        </div>
    })
}

#[component]
pub async fn help(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let labels = tool.labels(locale);
    let desk = &locale.text().desk;
    let (guide, privacy) = match tool {
        Tool::Audio => (
            AudioEngine::offered()
                .map(|e| {
                    format!(
                        "\u{2066}{}\u{2069} — {}.",
                        Locale::audio_engine(e),
                        locale.upload_limits(e)
                    )
                })
                .collect::<Vec<_>>()
                .join(" "),
            locale.audio_privacy(None),
        ),
        Tool::Scan => (
            format!(
                "{} {}",
                locale.ocr_limits(Engine::Drive),
                locale.ocr_limits(Engine::Waraqa)
            ),
            locale.ocr_privacy_pending(),
        ),
        Tool::Vowels => (
            format!(
                "{} {}",
                desk.limit.replace("{n}", &MAX_TEXT_CHARACTERS.to_string()),
                locale.diacritization_limits()
            ),
            locale.diacritization_privacy(),
        ),
    };
    Ok(view! {
        <dialog id="help" aria-labelledby="help-title">
            <form method="dialog">
                <h2 id="help-title">(desk.using)</h2>
                <button class="icon-button" aria-label=(desk.close) autofocus=(true)>
                    icon(data: icons::CLEAR, size: 20)
                </button>
            </form>
            <div class="help-body">
                <div class="help-heading">
                    (tool.miniature())
                    <h3>(labels.nav)</h3>
                </div>
                <p>(guide)</p>
                <details open=(true)>
                    <summary>(desk.try_help)</summary>
                    <p>(labels.usage)</p>
                </details>
                <details>
                    <summary>(desk.save_help)</summary>
                    <p>(desk.save)</p>
                </details>
                <details>
                    <summary>(desk.privacy)</summary>
                    <p>(privacy)</p>
                </details>
            </div>
        </dialog>
    })
}

#[component]
pub async fn picker(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let text = locale.text();
    let (choose, sample) = match tool {
        Tool::Audio => (text.transcription.choose_file, RECORDING),
        Tool::Scan => (text.ocr.choose_file, PAGE),
        Tool::Vowels => (text.diacritization.choose_file, DOCUMENT),
    };
    Ok(view! {
        <span class="dropzone-icon">
            if tool == Tool::Audio {
                icon(data: icons::RECORDING_FILE, size: 52)
            } else {
                icon(data: icons::PRINTED_FILE, size: 52)
            }
        </span>
        <p class="dropzone-title">
            icon(data: icons::UPLOAD, size: 20)
            (choose)
        </p>
        <button
            type="button"
            class="try-file"
            data-example=(sample)
            data-failed=(text.desk.example_error)
        >
            (text.desk.try_example)
            <span>(text.desk.example)</span>
        </button>
    })
}

#[component]
pub async fn card(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let text = locale.text();
    let desk = &text.desk;
    let labels = tool.labels(locale);
    let formats = match tool {
        Tool::Audio => text.transcription.output_formats,
        Tool::Scan => text.ocr.output_formats,
        Tool::Vowels => text.diacritization.output_formats,
    };
    Ok(view! {
        <section class="sample-card" aria-labelledby="example-title">
            match tool {
                Tool::Audio => {
                    <div class="art tapeArt">
                        (Unescaped::new_unchecked(include_str!("app/samples/ribbon.svg")))
                        <button type="button" id="tapTape" aria-label=(desk.play)>
                            (Unescaped::new_unchecked(
                                include_str!("app/samples/transcribe.svg"),
                            ))
                        </button>
                    </div>
                }
                Tool::Scan => {
                    <div class="art readingDesk">
                        (Unescaped::new_unchecked(include_str!("app/samples/ocr.svg")))
                    </div>
                }
                Tool::Vowels => {
                    <div class="art scriptorium">
                        (Unescaped::new_unchecked(
                            include_str!("app/samples/diacritize.svg"),
                        ))
                    </div>
                }
            }
            <div class="example">
                example_title(locale: locale, tool: tool)
                match tool {
                    Tool::Audio => {
                        player(locale: locale, example: true)
                        <div class="quote" dir="rtl">
                            (Unescaped::new_unchecked(
                                include_str!("app/samples/quote.svg"),
                            ))
                            <p data-lines=(TRANSCRIPT) id="spoken" lang="ar">
                                (TRANSCRIPT.lines().next().unwrap_or_default())
                            </p>
                        </div>
                    }
                    Tool::Scan => {
                        <p
                            id="excerpt"
                            class="card-verse"
                            lang="ar"
                            dir="rtl"
                            role="group"
                            tabindex="0"
                            aria-label=(desk.keys)
                        >
                            (TRANSCRIPT.lines().next().unwrap_or_default())
                        </p>
                        <p class="lensHint">
                            icon(data: icons::SEARCH, size: 16)
                            (desk.lens)
                        </p>
                    }
                    Tool::Vowels => {
                        <p
                            id="excerpt"
                            class="card-verse marks"
                            lang="ar"
                            dir="rtl"
                            data-original=(STORY)
                            data-shakkelha=(SHAKKELHA)
                            data-catt=(CATT)
                        ></p>
                    }
                }
                <div class="showmore">
                    <a href=(tool.example(cx))>
                        (labels.more)
                        <span class="forward">
                            icon(data: icons::FORWARD, size: 18)
                        </span>
                    </a>
                    <bdi dir="ltr">(formats)</bdi>
                </div>
            </div>
        </section>
    })
}

#[component]
pub async fn player(cx: &Cx, locale: Locale, example: bool) -> Result<impl View> {
    let desk = &locale.text().desk;
    Ok(view! {
        <div
            class="player"
            data-timings=(example.then_some(include_str!("app/samples/fajr.srt")))
            dir="ltr"
            data-play=(desk.play)
            data-pause=(desk.pause)
            data-error=(desk.play_error)
            hidden=(!example)
        >
            <audio preload="metadata" data-sample=(example.then_some(RECORDING))></audio>
            <button type="button" class="play" aria-label=(desk.play)>
                icon(data: icons::PLAY, size: 20)
                icon(data: icons::PAUSE, size: 20)
            </button>
            <div class="wave">
                if example {
                    (Unescaped::new_unchecked(include_str!("app/samples/wave.svg")))
                }
                <input
                    type="range"
                    min="0"
                    step="0.01"
                    value="0"
                    aria-label=(desk.seek)
                >
            </div>
            <span class="clock"></span>
            <span role="status" class="play-error"></span>
        </div>
    })
}

#[component]
pub async fn example_heading(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let labels = tool.labels(locale);
    let desk = &locale.text().desk;
    Ok(view! {
        <div class="sample-heading">
            <a class="icon-button forward" href=(tool.url(cx)) aria-label=(labels.nav)>
                icon(data: icons::BACK, size: 20)
            </a>
            (tool.miniature())
            <div>
                <p>
                    (labels.nav)
                    " · "
                    (desk.sample)
                </p>
                <h1>(desk.title)</h1>
            </div>
        </div>
    })
}

#[component]
async fn example_title(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let labels = tool.labels(locale);
    let desk = &locale.text().desk;
    Ok(view! {
        <div class="exampleHead">
            <h2 id="example-title">
                (desk.title)
                <span class="example-label">(labels.kind)</span>
            </h2>
            if tool == Tool::Scan {
                <div class="toolBarMini">
                    <button class="ic" data-act="prevLine" aria-label=(desk.previous)>
                        <span class="forward">icon(data: icons::BACK, size: 18)</span>
                    </button>
                    <bdi id="readingCount" dir="ltr">"1 / 5"</bdi>
                    <button class="ic" data-act="nextLine" aria-label=(desk.next)>
                        <span class="forward">icon(data: icons::NEXT, size: 18)</span>
                    </button>
                    <span class="visually-hidden" id="lensStatus" role="status"></span>
                </div>
            }
            if tool == Tool::Vowels {
                <div class="toolBarMini">
                    <button
                        id="inkToggle"
                        data-act="ink"
                        class="miniInk"
                        data-hide=(desk.hide_marks)
                        data-show=(desk.show_marks)
                    >
                        icon(data: icons::PEN, size: 18)
                        <span>(desk.hide_marks)</span>
                    </button>
                    <button
                        class="ic replay"
                        data-act="rewrite"
                        aria-label=(desk.repeat)
                    >
                        icon(data: icons::REPLAY, size: 18)
                    </button>
                </div>
            }
        </div>
    })
}
