# Tests

## Rust tests

Run `cargo test --locked` with `ffmpeg` (built with libopus) and `ffprobe` on PATH (if `/tmp` is a small tmpfs, point `TMPDIR` at a directory on disk). Unit tests live next to the code. `tests/transcription.rs` starts the real router against a local Wit mock on ephemeral ports and drives it over HTTP: MP3 and M4A uploads through to the downloads, refusals and queue limits, upstream failures, silent recordings, Arabic and English recognition, upload-size boundaries, and both page languages. Assets are bundled from the test executable and the fonts are vendored, so the tests need no network once dependencies are fetched. See [fixtures/README.md](fixtures/README.md) for the recordings.

## Browser tests

`tests/browser/` drives the real site with Playwright in Arabic and English, at desktop and phone widths. It checks persistent input and same-document completion, accurate upload stages, repeated jobs and recovery, search and copy, OCR source/text pairing, downloads, and keyboard navigation. Chromium is the default; the search/highlight tests also exercise WebKit explicitly. Run from the repository root:

```sh
npm ci --prefix tests/browser
npx --prefix tests/browser playwright install --with-deps --only-shell chromium
npx --prefix tests/browser playwright install --with-deps webkit
cargo build --locked --bin arlang-tools --example mock_wit --example mock_ocr
topcoat asset bundle --bin arlang-tools
npm test --prefix tests/browser
```

It starts mock Wit on port 9804, the site with mock Drive, real local TinyASR, real local Waraqa OCR, and real diacritization on port 3204, and the site without TinyASR, OCR or diacritization on port 3205. All three ports must be free. Set `TAHWEEL_TEST_PDFIUM` to the pinned PDFium library for OCR browser tests, and provision the TinyASR, diacritization and Waraqa models and runtime as described below before running the browser suite. CI runs it on pull requests and keeps traces and screenshots of failures as the `browser-failures` artifact.

Run the same suite with `BROWSER=webkit npm test --prefix tests/browser` for all changed workflows in WebKit. The named Chromium/WebKit search and highlight cases always use their named engine. Clipboard success uses the real Chromium clipboard; WebKit uses exact-payload readback because Playwright cannot grant that engine clipboard permissions. Denied and missing clipboard cases exercise the actual shared fallback in both engines. This is desktop WebKit on Linux, not a physical Safari/iOS check. On the shared fleet machine, use `browser-suite` (or `BROWSER=webkit browser-suite`) so build, bundle and tests hold the machine lock.

The opt-in TinyASR tests cover real Arabic speech from the site's sample, timed TXT/SRT output, the queue cap, conflicting or missing model selections, and the ten-minute boundary for MP3 and M4A. They assert that no audio reaches mock Wit. The browser suite adds session persistence, privacy notices, copying and unavailable-engine behavior in both locales.

`examples/mock_wit.rs` explains how to try the site by hand without Wit tokens.

## OCR tests

`tests/ocr.rs` uses a local Drive mock with fresh generated keys, PNG/JPEG images and generated PDFs, plus an opt-in real-model test for local Waraqa v1 sharing the ONNX Runtime with diacritization. Set `TAHWEEL_TEST_PDFIUM` to include PDF validation, the 1,000-page Drive and 25-page Waraqa limits, and cancellation cleanup tests. CI installs the pinned library using `deploy/pdfium.sh`. The tests cover both interface languages, partial model availability, all three downloads, progress, queue limits, invalid uploads, unavailable credentials and upload deletion. They never use production credentials. `tests/browser/ocr.spec.js` covers both languages in Chromium, including Drive and Waraqa model switching, session persistence, 25-page Waraqa and 1,000-page Drive caps, real Arabic Waraqa OCR, live progress, page previews, TXT/DOCX/JSON downloads, errors and unavailable OCR with working transcription. Set `OCR_SCREENSHOT_DIR` to an existing directory to save successful upload/result screenshots.

`python3 tests/deploy_env.py` verifies generated credential JSON through the installed Docker Compose parser, without starting containers or accessing real keys.

## Diacritization tests

The library tests cover queue cancellation, bounded engine reuse, Unicode text streaming, document validation, temporary-file cleanup, and download lifetime without loading models. `tests/tashkeel.rs` adds HTTP coverage for discovery, unavailable service, private results, and request limits. The ignored tests use both real models to check reference diacritics, text limits, source preservation, TXT/DOCX downloads, validation errors, and cancellation.

Provision the pinned artifacts and run the real-model tests on Linux x64:

```sh
sh deploy/pdfium.sh amd64 /tmp/arabi-pdfium
sh deploy/onnxruntime.sh amd64 /tmp/arabi-onnxruntime
sh deploy/tashkeel-models.sh /tmp/arabi-tashkeel-models
sh deploy/waraqa-models.sh /tmp/arabi-waraqa-models
sh deploy/tinyasr-models.sh /tmp/arabi-tinyasr-models
export TAHWEEL_TEST_PDFIUM=/tmp/arabi-pdfium/lib/libpdfium.so
export ORT_DYLIB_PATH=/tmp/arabi-onnxruntime/libonnxruntime.so
export TASHKEEL_MODEL_CACHE=/tmp/arabi-tashkeel-models
export WARAQA_MODEL_CACHE=/tmp/arabi-waraqa-models
export TINYASR_MODEL_CACHE=/tmp/arabi-tinyasr-models
cargo test --locked -- --ignored --test-threads=1
```

Keep these variables set for the browser suite. `tests/browser/diacritization.spec.js` covers both languages, model switching without losing the source, copy/download, Unicode limits, TXT/DOCX uploads, validation errors (a wrong file named in its message), cancellation retries after network failures, completion winning a cancellation race, privacy, and unavailable service. It also checks the one-container layout: input and output side by side at the same height, the output's text level with the input's and without a resize grip, the model label and the two quiet actions on one header row level with the tabs, and the Diacritize button as the only filled button. DOCX regressions distinguish unsupported Word content from input/output limits and check that internal diagnostics never appear in the page. It uses real CPU inference. Set `DIACRITIZATION_SCREENSHOT_DIR` to an existing directory to save successful desktop and mobile screenshots.

## Search and transcript review

`search.spec.js` calls the bundled `arabiTools.search.find` on a real result page in Chromium and WebKit. It covers literal matching, exact/harakat/tatweel options, canonical equivalence, original UTF-16 grapheme spans, emoji, retained marks and letter distinctions, blank content and segment boundaries. Adapter tests cover unmounted pages, complete counts, focus, wraparound and stale work. WebKit must be installed for these focused cases (`npx --prefix tests/browser playwright install webkit`).

Highlights use CSS Custom Highlight ranges when available, with range-positioned backgrounds as the fallback; neither path splits text nodes or changes Arabic shaping. The fallback repaints after resizing and font loading. Browsers without `Intl.Segmenter` show a localized search-unavailable explanation while keeping reading, copy and downloads available. Copy-all reconstructs the TXT representation from immutable cue text, with an exceptional server-provided payload when SRT cue parsing folded original line breaks. Clipboard failure creates a selectable panel for the requested scope and reveals it with minimal scrolling; closing it or removing the result discards the panel.

`transcript.spec.js` checks both locales at desktop and 320 CSS pixels, initial/live result enhancement and disposal, copy scopes and denied/missing clipboard fallback, timestamp preferences, one short time format for rows, the cue picker and the active match, each cue's labelled Copy, the header and toolbar on one row at desktop width, a compact visible match count with the full position announced, a page-scrolled transcript on phones, original TXT/SRT bytes and filenames, successful silence, and both highlight implementations in Chromium and WebKit. It generates 2160 five-second cues (a three-hour, roughly 26,000-word transcript) in the actual viewer, reports rendering/search measurements, and checks that the final cue remains searchable and copy-all contains every cue. No real recognition service is used. The mock's varied text is described in [fixtures/README.md](fixtures/README.md).

## OCR review browser coverage

`tests/browser/ocr-review.spec.js` covers paired source/text pages (including a blank middle page), Arabic/English desktop and 320px keyboard views, one toolbar over both columns with the page and its text starting level, the Original/Text switch, the zoom menu (fit choices and steps) and the header's Copy menu (all text or this page), PDF/image recovery without uploading, invalid page entries, clipboard fallback for the requested scope, unchanged downloads, and cleanup of workers/object URLs after a live result is removed. The shared search toolbar uses the adapter at `window.arabiTools.ocrReview.get(root)`. A 1,000-page fixture searches the unmounted final page and copies all page text; it reports search/page-switch times, result element count, canvas bounds at high pixel density and Chromium heap/DOM measurements as a test attachment. Only the current source page is rasterized.

Run `npm test --prefix tests/browser -- ocr-review.spec.js` after the build and asset bundle above. For the focused WebKit run, install Playwright WebKit and use `OCR_REVIEW_BROWSER=webkit npm test --prefix tests/browser -- ocr-review.spec.js`. The narrow cases also check the source zoom and open menus at 200% text in both languages. `OCR_SCREENSHOT_DIR` saves desktop, narrow, missing-source and preview-error evidence. On the shared fleet machine use its `browser-suite` wrapper for these commands. The synthetic source fixtures and their generator are documented in [fixtures/README.md](fixtures/README.md#ocr-review).

## Persistent workspaces

Enhanced submissions on `/diacritize`, `/transcribe` and `/ocr` keep the source node and document mounted and display the accepted job's private recovery link. `workspace.spec.js` proves the diacritization signal bridge before hydration, source identity/selection/scroll/focus, consecutive jobs and HTTP cancellation, socket reconnection without another reservation, and honest recovery after delayed or incomplete rendering. `workspace-lifecycle.spec.js` checks browser-held source ownership and cleanup, previous results across failed retries, distinct reservation/upload/validation states, locale redirect targets and draft-loss explanations, history/reload, missing jobs, copy after download unavailability, the drop zone alone until a file is chosen, then one bar that folds into the top row of the result's card beside the result of the file still chosen (and waits while the visitor has scrolled past it), the reading position holding still when the next result replaces the previous one above lines that fold away, each page's single privacy line, and the diacritics note shown only while the text has diacritics. The existing tool specs still cover formats, exact exports, validation, admission and cancellation; their navigation assumptions now use recovery links and a document sentinel.

The `workspace_` Rust integration tests drive the real Topcoat shard/socket routes with short test-only queue intervals. They check queue-position/status rendering, no-store responses, invalid/missing IDs, survival while watched, abandonment cleanup, and release of terminal result owners while a socket stays open. Production queue intervals and result retention are unchanged. `tests/support/runtime.rs` is a minimal test socket client; application code uses Topcoat's documented event/signal bridge.

Run the focused browser tests with `npm test --prefix tests/browser -- workspace.spec.js workspace-lifecycle.spec.js` after building and bundling as above. The image source for the lifecycle checks is a small PNG generated with Python's standard library; transcription uses the existing speech fixture. These checks need no additional browser or Rust dependency.

`review-recovery.spec.js` checks ASR/OCR uploads dropped before reaching the application: the original file and document stay mounted, recovery revokes the unused upload URL, and a retry completes without reloading. It also drops responses after accepted uploads and checks that only one job is submitted, and uses the keyboard to clear and immediately retype a search in both toolbars. These cases run in both languages. Additional cases drop the recovery request or its response, or leave it pending until the XHR timeout, to verify an independent retry after network failures. Delayed recovery checks preserve visible keyboard focus and a previous result's source/download ownership. The keep-open cases drive controlled queued/running/completed observation updates through the real mounted forms so fast fixture jobs cannot skip those states; they check localized warnings at desktop and 320px, including terminal updates whose result markup is incomplete. Set `RECOVERY_SCREENSHOT_DIR` to save the six localized phone progress states. Rust queue and HTTP tests additionally prove that recovery preserves receiving, queued, running and finished work, and that repeating recovery after a lost response is safe.

Run these regressions with `npm test --prefix tests/browser -- review-recovery.spec.js workspace-lifecycle.spec.js workspace.spec.js`, and repeat with `BROWSER=webkit` for the second engine.

## Integrated result review and shell

`integration.spec.js` submits OCR and transcription through their real workspace forms and checks in-place enhancement, exact browser File ownership, search over all recognized text, shared copy payloads, and replacement of result/source/download/search state across jobs. OCR search moves the source and text together across a blank middle page and preserves zoom. Language changes return to the accepted job; reload and source reselection keep text/downloads without another recognition request. The diacritization case verifies the same copy helper with its existing read-only output-selection fallback.

`shell.spec.js` checks the skip link, keyboard focus, canonical source link, the footer's account names and its email link named by its own text, one page width for the header and every tool in both languages, both directions and 320px reflow, including skip navigation with JavaScript disabled. Production asset checks in `.github/workflows/container.yml` verify bundled scripts, the PDF.js module/worker and image decoders with a deep-job Referer. Browser tests render the actual PDF from a deep result route. See [deployment](../docs/deploy.md) and [the vendored PDF.js notes](../src/app/vendor/pdfjs/README.md) for packaging and dependency details.

`file-labels.spec.js` checks literal filenames in every tool's rejection message and OCR source reselection, including dollar replacement tokens and mixed-direction names. It also checks that a retained transcript/OCR result shows its own filename when the selected input changes or is removed. Both languages are covered. The shell checks also keep the brand link and wordmark within 320px with 200% text.

`result-fallbacks.spec.js` checks both languages when a job completes with its recovery link focused, and keeps that focus until the visitor moves on. It also opens completed diacritization and OCR job pages without JavaScript at 1280px and 320px, checking the placement of result actions, visible OCR page headings, and working downloads.
