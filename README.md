# arabi.tools

Free Arabic language tools on the web at [arabi.tools](https://arabi.tools): audio transcription, PDF/image text recognition, and text/TXT/DOCX diacritization with Shakkelha and CATT, with Arabic and English interfaces. A project of the nonprofit [iEasyBooks](https://ieasybooks.com) initiative.

The homepage opens the transcription tool. Each tool has a [worked example](src/app/samples/README.md) you can open without uploading anything. You can also load its input and run it yourself.

Play and search a transcript, compare recognized text with the original PDF or image, or review diacritized text beside its source. Results stay read-only and can be reopened with the job link. Audio playback uses the file in the current tab. After a reload the transcript remains available without playback, and OCR previews need the original file selected again.

Choose Wit.ai (default, up to 3 hours) or TinyASR (Arabic recordings up to 10 minutes). TinyASR runs on our server and never forwards audio to Wit. Both support MP3 and M4A up to 99 MB and produce the same timed reader, TXT and SRT downloads.

When Wit leaves a small part of a recording unfinished, the transcript, copied text and downloads mark each missing interval. A job fails if no confirmed text survives an unfinished response, three consecutive speech chunks fail without returning any confirmed text, or more than 20% of detected speech is unresolved. MP3 files are checked locally for decoding errors before transcription. If the check fails, export a fresh copy from the original recording.

## Run locally

Install the pinned Rust toolchain and development tools with `mise install`, set `WIT_TOKENS_AR` to one or more comma-separated Wit tokens, then run `topcoat dev` and open `http://127.0.0.1:3000`. Topcoat builds the app and its assets; `ffmpeg` (built with libopus, as Wit receives Opus audio) and `ffprobe` must be on `PATH`.

Without Wit tokens, run a local stand-in for Wit with `cargo run --example mock_wit`, then start the site with `WIT_API_URL=http://127.0.0.1:9876 WIT_TOKENS_AR=dev topcoat dev`.

To enable TinyASR, run `sh deploy/tinyasr-models.sh "$PWD/target/models"` and export `TINYASR_MODEL_CACHE="$PWD/target/models"` before starting the app. See [TinyASR setup and licensing](docs/deploy.md#local-tinyasr-transcription) for packaging and builds without TinyASR.

For OCR, set `DRIVE_SERVICE_ACCOUNTS` to a JSON array of service-account keys with Drive storage for Google Drive OCR (up to 1,000 pages) and/or provision the pinned Waraqa v1 ONNX models via `WARAQA_MODEL_CACHE` for local Arabic OCR (up to 25 pages, preserving diacritics), and make PDFium chromium/8206 available beside the binary or via `TAHWEEL_PDFIUM`. OCR remains available whenever at least one engine initializes, disabling only the unavailable choice. See [deployment](docs/deploy.md#ocr-runtime-and-credentials) for credential formatting and runtime packaging.

For diacritization and local Waraqa OCR, provision the pinned models and ONNX Runtime 1.32.0 before starting the site, then set `TASHKEEL_MODEL_CACHE`, `WARAQA_MODEL_CACHE`, and `ORT_DYLIB_PATH`. The container includes all local models and the shared runtime; local setup and real-model test commands are in [deployment](docs/deploy.md#local-onnx-runtime-and-models). Missing or invalid files leave only the affected tool or OCR engine temporarily unavailable while other configured tools keep working. Inference uses the `tashkeel` 0.1.1 and `waraqa` 0.1.0 Rust libraries on the CPU; submitting a job never downloads models.

IBM Plex Sans Arabic, Noto Naskh Arabic UI, FajrReading and Aref Ruqaa are [bundled locally](src/app/fonts/README.md), so asset bundling needs no font downloads.

Run the checks listed in [AGENTS.md](AGENTS.md#verification) before sending changes; [tests/README.md](tests/README.md) describes the integration tests.

## Deploy

See [deployment, releases, and rollback](docs/deploy.md) for the Docker Compose and Cloudflare Tunnel setup.
