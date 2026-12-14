//! The site's pages. Each module under `app/` serves the URL of its module path.

pub(crate) mod diacritize;
mod download;
mod health;
mod language;
pub(crate) mod ocr;
pub(crate) mod transcribe;
mod upload;

use std::fmt::Write;

use serde_json::{Value, json};
use topcoat::{
    Result,
    asset::{Asset, AssetBundle, AssetConfig, RouterBuilderAssetExt, asset},
    context::{Cx, context},
    cookie::{CookieLayer, Key},
    font::{Font, font},
    icon::icon,
    router::{
        Body, ForwardedHeader, HeaderName, Router, RouterBuilderDiscoverExt, Slot, StatusCode,
        TrustedProxies,
        content::Json,
        error::NotFoundError,
        header::{CACHE_CONTROL, CONTENT_TYPE},
        href, layout, module_router, not_found, page,
        request::uri,
        response::{IntoResponse, Response},
        route,
    },
    runtime::RuntimeLayer,
    view::{Unescaped, View, component, error_boundary, view},
};

use crate::i18n::Locale;
use crate::icons;
use crate::meta::{PageMeta, origin};
use crate::tools::diacritization::Diacritization;
use crate::tools::ocr::Ocr;
use crate::tools::transcription::Transcription;

use crate::studio::{self, Tool};

const STUDIO: Asset = asset!("./app/studio.css");
const EXAMPLES: Asset = asset!("./app/examples.js");
const ILLUSTRATIONS: Asset = asset!("./app/illustrations.js");
const STYLES: Asset = asset!("./app/styles.css");

// The logo, and the images made from it by `scripts/render-images.mjs`.
const LOGO: Asset = asset!("./app/images/logo.svg");
const APPLE_TOUCH_ICON: Asset = asset!("./app/images/apple-touch-icon.png");
const ICON_192: Asset = asset!("./app/images/icon-192.png");
const ICON_512: Asset = asset!("./app/images/icon-512.png");
const FAVICON: &[u8] = include_bytes!("app/images/favicon.ico");
/// Link-preview cards, 1200 by 630 pixels, in each language.
const PREVIEW_AR: Asset = asset!("./app/images/og-ar.png");
const PREVIEW_EN: Asset = asset!("./app/images/og-en.png");

/// The page background, also the browser's toolbar color.
const THEME_COLOR: &str = "#fcfcf9";

/// The initiative behind the site.
const INITIATIVE_URL: &str = "https://ieasybooks.com";

/// The site's router. `assets` must be bundled from the same build.
pub fn router(
    client_ip_header: Option<&HeaderName>,
    transcription: Transcription,
    ocr: Ocr,
    diacritization: Diacritization,
    assets: AssetBundle,
) -> anyhow::Result<Router> {
    let mut router = module_router!()
        .discover()
        .assets(assets)
        .layer(CookieLayer::new())
        // Jobs do not survive a restart, so their cookie-signing key need not either.
        .with(Key::generate())
        .with(transcription)
        .with(ocr)
        .with(diacritization);
    if let Some(header) = client_ip_header {
        // The proxy in front of the app is the only way in, so trust its header.
        router = router.trusted_proxies(
            TrustedProxies::new()
                .nearest(1)
                .header(ForwardedHeader::Single(header.clone())),
        );
    }
    Ok(router.layer(RuntimeLayer::new()).build())
}

not_found!();

const BODY_FONT: Font = font! {
    "Plex",
    @font-face {
        font-weight: 400;
        font-display: swap;
        src: url(asset!("./app/fonts/plex/400.woff2")) format("woff2");
    }
    @font-face {
        font-weight: 500;
        font-display: swap;
        src: url(asset!("./app/fonts/plex/500.woff2")) format("woff2");
    }
    @font-face {
        font-weight: 600;
        font-display: swap;
        src: url(asset!("./app/fonts/plex/600.woff2")) format("woff2");
    }
};
const READING_FONT: Font = font! {
    "Naskh",
    @font-face {
        font-weight: 400 700;
        font-display: swap;
        src: url(asset!("./app/fonts/noto-naskh-arabic-ui/NotoNaskhArabicUI.woff2")
        ) format("woff2");
    }
};
const LETTERING_FONT: Font = font! {
    "Ruqaa",
    @font-face {
        font-weight: 400;
        font-display: swap;
        src: url(asset!("./app/fonts/ruqaa/ruq.woff2")) format("woff2");
    }
};
const MARKED_FONT: Font = font! {
    "Fajr",
    @font-face {
        font-weight: 400;
        font-display: swap;
        src: url(asset!("./app/fonts/noto-naskh-arabic-ui/fajr.woff2")) format("woff2");
    }
};

#[layout]
async fn layout(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let locale = Locale::of(cx);
    let text = locale.text();
    let tool = match uri(cx).path().split('/').nth(1) {
        Some("ocr") => Tool::Scan,
        Some("diacritize") => Tool::Vowels,
        _ => Tool::Audio,
    };
    Ok(view! {
        <!DOCTYPE html>
        <html lang=(locale.code()) dir=(locale.dir())>
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                head_meta(locale: locale)
                topcoat::font::link(font: BODY_FONT)
                topcoat::font::link(font: READING_FONT)
                topcoat::font::link(font: LETTERING_FONT)
                topcoat::font::link(font: MARKED_FONT)
                <link rel="stylesheet" href=(STYLES)>
                <link rel="stylesheet" href=(STUDIO)>
                <script src=(EXAMPLES) defer=(true)></script>
                <script src=(ILLUSTRATIONS) defer=(true)></script>
                topcoat::dev::script()
            </head>
            <body data-tool=(tool.slug())>
                <a class="skip-link" href="#main-content">(text.skip_to_main)</a>
                header(locale: locale, tool: tool)
                <main class="page" id="main-content" tabindex="-1">
                    error_boundary(
                        fallback: move |error| {
                            if error.downcast_ref::<NotFoundError>().is_none() {
                                return Err(error);
                            }
                            Ok(
                                view! {
                                    (StatusCode::NOT_FOUND)
                                    missing_page(locale: locale)
                                },
                            )
                        },
                        (slot)
                    )
                </main>
                <footer class="site-footer">
                    <div class="container footer-inner">
                        icon(data: icons::BOOK, size: 19)
                        (text.initiative_before)
                        <strong>(text.initiative_name)</strong>
                    </div>
                </footer>
                studio::help(locale: locale, tool: tool)
                // Deferred tool controllers start before runtime hydration, even on a slow connection.
                topcoat::runtime::script()
            </body>
        </html>
    })
}

/// The page's title, description and indexing, link previews, icons and structured data.
#[component]
async fn head_meta(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = locale.text();
    let origin = origin(cx);
    let meta = page_meta(cx, locale, &origin);
    let url = format!("{origin}{}", uri(cx).path());
    let preview = match locale {
        Locale::Ar => PREVIEW_AR,
        Locale::En => PREVIEW_EN,
    };
    let preview = format!(
        "{origin}{}",
        context::<AssetConfig>(cx).resolve(cx, preview)
    );
    // `<` is escaped so the data cannot end the script early.
    let structured_data = meta
        .structured_data
        .map(|data| Unescaped::new_unchecked(data.to_string().replace('<', "\\u003c")));
    Ok(view! {
        <title>(meta.title.as_str())</title>
        <meta name="description" content=(meta.description.as_str())>
        if meta.index {
            <link rel="canonical" href=(url.as_str())>
        } else {
            <meta name="robots" content="noindex">
        }
        <meta name="theme-color" content=(THEME_COLOR)>
        <link rel="icon" href=(href!(favicon)) sizes="48x48">
        <link rel="icon" href=(LOGO) type="image/svg+xml">
        <link rel="apple-touch-icon" href=(APPLE_TOUCH_ICON)>
        <link rel="manifest" href=(href!(manifest))>
        <meta property="og:type" content="website">
        <meta property="og:site_name" content=(text.site_name)>
        <meta property="og:title" content=(meta.title.as_str())>
        <meta property="og:description" content=(meta.description.as_str())>
        <meta property="og:url" content=(url.as_str())>
        <meta property="og:image" content=(preview.as_str())>
        <meta property="og:image:width" content="1200">
        <meta property="og:image:height" content="630">
        <meta property="og:image:alt" content=(text.preview_alt)>
        <meta property="og:locale" content=(locale.og_locale())>
        for other in Locale::ALL {
            if other != locale {
                <meta property="og:locale:alternate" content=(other.og_locale())>
            }
        }
        <meta name="twitter:card" content="summary_large_image">
        if let Some(structured_data) = structured_data {
            <script type="application/ld+json">(structured_data)</script>
        }
    })
}

/// What the requested page tells search engines: the home page, a tool's page, or a page that
/// does not exist, which stays out of search results.
fn page_meta(cx: &Cx, locale: Locale, origin: &str) -> PageMeta {
    let text = locale.text();
    if uri(cx).path() == href!(home).resolve(cx) {
        return PageMeta {
            title: format!("{} — {}", text.site_name, text.tagline),
            description: text.description.to_owned(),
            index: true,
            structured_data: Some(site_data(locale, origin)),
        };
    }
    transcribe::meta(cx, locale, origin)
        .or_else(|| ocr::meta(cx, locale, origin))
        .or_else(|| diacritize::meta(cx, locale, origin))
        .unwrap_or_else(|| {
            PageMeta::private(
                locale.page_title(text.not_found_title),
                text.description.to_owned(),
            )
        })
}

/// The site and the initiative behind it, as schema.org data.
fn site_data(locale: Locale, origin: &str) -> Value {
    let text = locale.text();
    json!({
        "@context": "https://schema.org",
        "@type": "WebSite",
        "name": text.site_name,
        "alternateName": Locale::ALL
            .iter()
            .filter(|other| **other != locale)
            .map(|other| other.text().site_name)
            .collect::<Vec<_>>(),
        "url": format!("{origin}/"),
        "description": text.description,
        "inLanguage": locale.code(),
        "publisher": {
            "@type": "Organization",
            "name": text.initiative_name,
            "url": INITIATIVE_URL,
        },
    })
}

/// Lets crawlers read the whole site and points them at the sitemap.
#[route(GET "./robots.txt")]
async fn robots(cx: &Cx) -> Result<String> {
    Ok(format!(
        "User-agent: *\nAllow: /\n\nSitemap: {}{}\n",
        origin(cx),
        href!(sitemap).resolve(cx)
    ))
}

/// The pages search engines should know about: the home page and each tool's page.
#[route(GET "./sitemap.xml")]
async fn sitemap(cx: &Cx) -> Result<Typed> {
    let origin = origin(cx);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for path in [
        href!(home).resolve(cx),
        href!(transcribe::page).resolve(cx),
        href!(ocr::page).resolve(cx),
        href!(diacritize::page).resolve(cx),
    ] {
        let _ = writeln!(xml, "  <url><loc>{origin}{path}</loc></url>");
    }
    xml.push_str("</urlset>\n");
    Ok(Typed::new("application/xml; charset=utf-8", xml))
}

/// The icon browsers ask for at the site's root.
#[route(GET "./favicon.ico")]
async fn favicon(cx: &Cx) -> Result<Typed> {
    Ok(Typed::new("image/x-icon", FAVICON))
}

/// The site's name, colors and icons, for adding it to a phone's home screen.
#[route(GET "./site.webmanifest")]
async fn manifest(cx: &Cx) -> Result<Json<Value>> {
    let locale = Locale::of(cx);
    let text = locale.text();
    let assets = context::<AssetConfig>(cx);
    Ok(Json(json!({
        "name": text.site_name,
        "short_name": text.site_name,
        "description": text.description,
        "lang": locale.code(),
        "dir": locale.dir(),
        "start_url": href!(home).resolve(cx),
        "display": "standalone",
        "background_color": THEME_COLOR,
        "theme_color": THEME_COLOR,
        "icons": [
            {"src": assets.resolve(cx, ICON_192), "sizes": "192x192", "type": "image/png"},
            {"src": assets.resolve(cx, ICON_512), "sizes": "512x512", "type": "image/png"},
        ],
    })))
}

/// A response with its own `Content-Type`, cached for a day.
struct Typed {
    content_type: &'static str,
    body: Body,
}

impl Typed {
    fn new(content_type: &'static str, body: impl Into<Body>) -> Self {
        Self {
            content_type,
            body: body.into(),
        }
    }
}

impl IntoResponse for Typed {
    fn into_response(self, _cx: &Cx) -> Result<Response> {
        Ok(Response::builder()
            .header(CONTENT_TYPE, self.content_type)
            .header(CACHE_CONTROL, "public, max-age=86400")
            .body(self.body)?)
    }
}

#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    Ok(view! { transcribe::workspace() })
}

#[component]
async fn missing_page(cx: &Cx, locale: Locale) -> Result<impl View> {
    let text = locale.text();
    Ok(view! {
        <section class="hero not-found">
            <div class="container container-narrow">
                <p class="error-code" dir="ltr">"404"</p>
                <h1>(text.not_found_title)</h1>
                <p class="lead">(text.not_found)</p>
                <p><a class="button primary" href=(href!(home))>(text.back_home)</a></p>
            </div>
        </section>
    })
}

#[component]
async fn tool_hero(
    cx: &Cx,
    locale: Locale,
    name: &'static str,
    lead: Option<&'static str>,
) -> Result<impl View> {
    Ok(view! {
        <section class="tool-hero">
            <div class="container">
                <p class="crumbs">
                    <a href=(href!(home))>(locale.text().all_tools)</a>
                </p>
                <h1>(name)</h1>
                if let Some(description) = lead {
                    <p class="lead">(description)</p>
                }
            </div>
        </section>
    })
}

#[component]
async fn header(cx: &Cx, locale: Locale, tool: Tool) -> Result<impl View> {
    let text = locale.text();
    Ok(view! {
        <header class="site-header">
            <div class="container header-inner">
                <a class="brand" href=(href!(home)) aria-label=(text.home_label)>
                    <img class="brand-logo" src=(LOGO) alt="" width="40" height="40">
                    <span class="brand-name">(text.site_name)</span>
                </a>
                <nav aria-label=(text.tools_title)>
                    for tab in Tool::ALL {
                        <a
                            href=(tab.url(cx))
                            aria-current=((tool == tab).then_some("page"))
                        >
                            (tab.icon())
                            <span>(tab.labels(locale).nav)</span>
                        </a>
                    }
                </nav>
                <div class="utilities">
                    <button id="guide" type="button" aria-haspopup="dialog">
                        icon(data: icons::HELP, size: 18)
                        (text.desk.help)
                    </button>
                    <form
                        class="language-switch"
                        data-reload-message=(text.workspace.language_reload)
                        method="post"
                        action=(href!(language::switch))
                    >
                        <input type="hidden" name="back" value=(uri(cx).path())>
                        for other in Locale::ALL {
                            if other != locale {
                                <button
                                    type="submit"
                                    name="lang"
                                    value=(other.code())
                                    lang=(other.code())
                                >
                                    icon(data: icons::TRANSLATE, size: 16)
                                    <span>(other.text().name)</span>
                                </button>
                            }
                        }
                    </form>
                </div>
            </div>
        </header>
    })
}
