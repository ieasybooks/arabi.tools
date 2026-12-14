//! Icons used across the site, each drawn in the text color. Includes Heroicons (MIT,
//! github.com/tailwindlabs/heroicons): outline icons are 24 px, solid icons 20 px, and micro icons
//! 16 px.

use topcoat::{icon::IconData, view::svg::ViewBox};

/// Choosing a file to upload.
pub const UPLOAD: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<g fill="none" stroke="currentColor" stroke-width="1.5"><path stroke-linecap="round" stroke-linejoin="round" d="M3 16.5v2.25A2.25 2.25 0 0 0 5.25 21h13.5A2.25 2.25 0 0 0 21 18.75V16.5m-13.5-9L12 3m0 0 4.5 4.5M12 3v13.5"/></g>"#,
);
/// A document.
pub const DOCUMENT: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M4.5 2A1.5 1.5 0 0 0 3 3.5v13A1.5 1.5 0 0 0 4.5 18h11a1.5 1.5 0 0 0 1.5-1.5V7.621a1.5 1.5 0 0 0-.44-1.06l-4.12-4.122A1.5 1.5 0 0 0 11.378 2H4.5Zm2.25 8.5a.75.75 0 0 0 0 1.5h6.5a.75.75 0 0 0 0-1.5h-6.5Zm0 3a.75.75 0 0 0 0 1.5h6.5a.75.75 0 0 0 0-1.5h-6.5Z" clip-rule="evenodd"/></g>"#,
);
/// A chosen recording.
pub const AUDIO: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M17.721 1.599a.75.75 0 0 1 .279.583v11.29a2.25 2.25 0 0 1-1.774 2.2l-2.041.44a2.216 2.216 0 0 1-.938-4.332l2.662-.577a.75.75 0 0 0 .591-.733V6.112l-8 1.73v7.684a2.25 2.25 0 0 1-1.774 2.2l-2.042.44a2.216 2.216 0 1 1-.935-4.331l2.659-.573A.75.75 0 0 0 7 12.529V4.236a.75.75 0 0 1 .591-.733l9.5-2.054a.75.75 0 0 1 .63.15Z" clip-rule="evenodd"/></g>"#,
);
/// A chosen image.
pub const IMAGE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M1 5.25A2.25 2.25 0 0 1 3.25 3h13.5A2.25 2.25 0 0 1 19 5.25v9.5A2.25 2.25 0 0 1 16.75 17H3.25A2.25 2.25 0 0 1 1 14.75v-9.5Zm1.5 5.81v3.69c0 .414.336.75.75.75h13.5a.75.75 0 0 0 .75-.75v-2.69l-2.22-2.219a.75.75 0 0 0-1.06 0l-1.91 1.909.47.47a.75.75 0 1 1-1.06 1.06L6.53 8.091a.75.75 0 0 0-1.06 0l-2.97 2.97ZM12 7a1 1 0 1 1-2 0 1 1 0 0 1 2 0Z" clip-rule="evenodd"/></g>"#,
);
/// A finished job.
pub const DONE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M10 18a8 8 0 1 0 0-16 8 8 0 0 0 0 16Zm3.857-9.809a.75.75 0 0 0-1.214-.882l-3.483 4.79-1.88-1.88a.75.75 0 1 0-1.06 1.061l2.5 2.5a.75.75 0 0 0 1.137-.089l4-5.5Z" clip-rule="evenodd"/></g>"#,
);
/// A failed or cancelled job.
pub const FAILED: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-8-5a.75.75 0 0 1 .75.75v4.5a.75.75 0 0 1-1.5 0v-4.5A.75.75 0 0 1 10 5Zm0 10a1 1 0 1 0 0-2 1 1 0 0 0 0 2Z" clip-rule="evenodd"/></g>"#,
);
/// A job that has not started yet.
pub const WAITING: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M10 18a8 8 0 1 0 0-16 8 8 0 0 0 0 16Zm.75-13a.75.75 0 0 0-1.5 0v5c0 .414.336.75.75.75h4a.75.75 0 0 0 0-1.5h-3.25V5Z" clip-rule="evenodd"/></g>"#,
);
/// Something the visitor must act on.
pub const WARNING: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M8.485 2.495c.673-1.167 2.357-1.167 3.03 0l6.28 10.875c.673 1.167-.17 2.625-1.516 2.625H3.72c-1.347 0-2.189-1.458-1.515-2.625L8.485 2.495ZM10 5a.75.75 0 0 1 .75.75v3.5a.75.75 0 0 1-1.5 0v-3.5A.75.75 0 0 1 10 5Zm0 9a1 1 0 1 0 0-2 1 1 0 0 0 0 2Z" clip-rule="evenodd"/></g>"#,
);
/// Privacy.
pub const LOCK: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 20.0, 20.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M10 1a4.5 4.5 0 0 0-4.5 4.5V9H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6a2 2 0 0 0-2-2h-.5V5.5A4.5 4.5 0 0 0 10 1Zm3 8V5.5a3 3 0 1 0-6 0V9h6Z" clip-rule="evenodd"/></g>"#,
);
/// A download.
pub const DOWNLOAD: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path d="M8.75 2.75a.75.75 0 0 0-1.5 0v5.69L5.03 6.22a.75.75 0 0 0-1.06 1.06l3.5 3.5a.75.75 0 0 0 1.06 0l3.5-3.5a.75.75 0 0 0-1.06-1.06L8.75 8.44V2.75Z"/><path d="M3.5 9.75a.75.75 0 0 0-1.5 0v1.5A2.75 2.75 0 0 0 4.75 14h6.5A2.75 2.75 0 0 0 14 11.25v-1.5a.75.75 0 0 0-1.5 0v1.5c0 .69-.56 1.25-1.25 1.25h-6.5c-.69 0-1.25-.56-1.25-1.25v-1.5Z"/></g>"#,
);
/// Copying text.
pub const COPY: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path d="M5.5 3.5A1.5 1.5 0 0 1 7 2h2.879a1.5 1.5 0 0 1 1.06.44l2.122 2.12a1.5 1.5 0 0 1 .439 1.061V9.5A1.5 1.5 0 0 1 12 11V8.621a3 3 0 0 0-.879-2.121L9 4.379A3 3 0 0 0 6.879 3.5H5.5Z"/><path d="M4 5a1.5 1.5 0 0 0-1.5 1.5v6A1.5 1.5 0 0 0 4 14h5a1.5 1.5 0 0 0 1.5-1.5V8.621a1.5 1.5 0 0 0-.44-1.06L7.94 5.439A1.5 1.5 0 0 0 6.878 5H4Z"/></g>"#,
);
/// Searching a result.
pub const SEARCH: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M9.965 11.026a5 5 0 1 1 1.06-1.06l2.755 2.754a.75.75 0 1 1-1.06 1.06l-2.755-2.754ZM10.5 7a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z" clip-rule="evenodd"/></g>"#,
);
/// Clearing a field.
pub const CLEAR: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path d="M5.28 4.22a.75.75 0 0 0-1.06 1.06L6.94 8l-2.72 2.72a.75.75 0 1 0 1.06 1.06L8 9.06l2.72 2.72a.75.75 0 1 0 1.06-1.06L9.06 8l2.72-2.72a.75.75 0 0 0-1.06-1.06L8 6.94 5.28 4.22Z"/></g>"#,
);
/// The previous match.
pub const UP: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M11.78 9.78a.75.75 0 0 1-1.06 0L8 7.06 5.28 9.78a.75.75 0 0 1-1.06-1.06l3.25-3.25a.75.75 0 0 1 1.06 0l3.25 3.25a.75.75 0 0 1 0 1.06Z" clip-rule="evenodd"/></g>"#,
);
/// The next match.
pub const DOWN: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M4.22 6.22a.75.75 0 0 1 1.06 0L8 8.94l2.72-2.72a.75.75 0 1 1 1.06 1.06l-3.25 3.25a.75.75 0 0 1-1.06 0L4.22 7.28a.75.75 0 0 1 0-1.06Z" clip-rule="evenodd"/></g>"#,
);
/// The previous page. Mirrored on Arabic pages.
pub const BACK: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M9.78 4.22a.75.75 0 0 1 0 1.06L7.06 8l2.72 2.72a.75.75 0 1 1-1.06 1.06L5.47 8.53a.75.75 0 0 1 0-1.06l3.25-3.25a.75.75 0 0 1 1.06 0Z" clip-rule="evenodd"/></g>"#,
);
/// The next page. Mirrored on Arabic pages.
pub const NEXT: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M6.22 4.22a.75.75 0 0 1 1.06 0l3.25 3.25a.75.75 0 0 1 0 1.06l-3.25 3.25a.75.75 0 0 1-1.06-1.06L8.94 8 6.22 5.28a.75.75 0 0 1 0-1.06Z" clip-rule="evenodd"/></g>"#,
);
/// Zooming out.
pub const MINUS: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path d="M3.75 7.25a.75.75 0 0 0 0 1.5h8.5a.75.75 0 0 0 0-1.5h-8.5Z"/></g>"#,
);
/// Zooming in.
pub const PLUS: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path d="M8.75 3.75a.75.75 0 0 0-1.5 0v3.5h-3.5a.75.75 0 0 0 0 1.5h3.5v3.5a.75.75 0 0 0 1.5 0v-3.5h3.5a.75.75 0 0 0 0-1.5h-3.5v-3.5Z"/></g>"#,
);
/// Going on to a page. Mirrored on Arabic pages.
pub const FORWARD: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M2 8a.75.75 0 0 1 .75-.75h8.69L8.22 4.03a.75.75 0 0 1 1.06-1.06l4.5 4.5a.75.75 0 0 1 0 1.06l-4.5 4.5a.75.75 0 0 1-1.06-1.06l3.22-3.22H2.75A.75.75 0 0 1 2 8Z" clip-rule="evenodd"/></g>"#,
);
/// Switching the page's language.
pub const TRANSLATE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 16.0, 16.0),
    r#"<g fill="currentColor"><path fill-rule="evenodd" d="M11 5a.75.75 0 0 1 .688.452l3.25 7.5a.75.75 0 1 1-1.376.596L12.89 12H9.109l-.67 1.548a.75.75 0 1 1-1.377-.596l3.25-7.5A.75.75 0 0 1 11 5Zm-1.24 5.5h2.48L11 7.636 9.76 10.5ZM5 1a.75.75 0 0 1 .75.75v1.261a25.27 25.27 0 0 1 2.598.211.75.75 0 1 1-.2 1.487c-.22-.03-.44-.056-.662-.08A12.939 12.939 0 0 1 5.92 8.058c.237.304.488.595.752.873a.75.75 0 0 1-1.086 1.035A13.075 13.075 0 0 1 5 9.307a13.068 13.068 0 0 1-2.841 2.546.75.75 0 0 1-.827-1.252A11.566 11.566 0 0 0 4.08 8.057a12.991 12.991 0 0 1-.554-.938.75.75 0 1 1 1.323-.707c.049.09.099.181.15.271.388-.68.708-1.405.952-2.164a23.941 23.941 0 0 0-4.1.19.75.75 0 0 1-.2-1.487c.853-.114 1.72-.185 2.598-.211V1.75A.75.75 0 0 1 5 1Z" clip-rule="evenodd"/></g>"#,
);
pub const HELP: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM9 9a3 3 0 1 1 4.4 2.65c-1.3.65-1.4 1-1.4 2.35m0 3h.01"/>"#,
);
pub const BOOK: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1Zm0 0v14"/>"#,
);
pub const REPLAY: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M3 11a9 9 0 1 1 2 7M3 5v6h6"/>"#,
);
pub const PLAY: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="currentColor" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M7 5.3q0-1.3 1.2-.7l11 6.6q1.2.8 0 1.6l-11 6.6Q7 20 7 18.7Z"/>"#,
);
pub const PAUSE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="currentColor" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M6 5h4v14H6zM14 5h4v14h-4z"/>"#,
);
pub const PEN: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 24.0, 24.0),
    r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M20.5 6.5 17.5 3 9 11.5l-2 6L13 15Zm-7-.2 3.3 3.5M4 21h15M3 11l3-1.5M6 6l3-1.5"/>"#,
);

pub const RECORDING_FILE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 56.0, 56.0),
    r##"<g stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path fill="#e3f0e7" d="M29 5H14a5 5 0 0 0-5 5v36a5 5 0 0 0 5 5h26a5 5 0 0 0 5-5V19L31 5Z"/><path fill="#fff" d="M30 5v10a5 5 0 0 0 5 5h10Z"/><path d="M17 30v4m5-8v12m5-16v20m5-15v10m5-8v6"/></g>"##,
);

pub const PRINTED_FILE: IconData = IconData::unescaped_unchecked(
    ViewBox::new(0.0, 0.0, 56.0, 56.0),
    r##"<g stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path fill="#e3f0e7" d="M29 5H14a5 5 0 0 0-5 5v36a5 5 0 0 0 5 5h26a5 5 0 0 0 5-5V19L31 5Z"/><path fill="#fff" d="M30 5v10a5 5 0 0 0 5 5h10Z"/><path d="M17 25h20m-20 6h20m-20 6h20m-13 6h13"/></g>"##,
);
