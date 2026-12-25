//! Runs the full site with local Drive and Wit mocks for browser tests. Start `mock_wit` first.
//! It serves port 3204 with mock Wit at port 9804; set `MOCK_SITE_PORT` and `WIT_API_URL` to
//! run another copy beside the browser suite.
use anyhow::Context;
use arlang_tools::{
    app,
    queue::Slots,
    tools::{RUNNING_JOBS, diacritization::Diacritization, ocr::Ocr, transcription::Transcription},
};
use std::path::PathBuf;
use std::time::Duration;
use tafrigh_wit::WitConfig;
use topcoat::{asset::AssetBundle, router::RouterService};

#[allow(dead_code)]
#[path = "../tests/support/drive.rs"]
mod drive;

fn opt_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let drive = drive::Drive::start_with_review(Duration::from_millis(750), true).await;
    let slots = Slots::new(RUNNING_JOBS);
    let runtime = opt_path("ORT_DYLIB_PATH");
    let ocr = Ocr::new(drive.config(), opt_path("TAHWEEL_TEST_PDFIUM"), &slots).await?;
    if let Some(cache) = opt_path("WARAQA_MODEL_CACHE") {
        ocr.initialize_waraqa(&cache, runtime.clone()).await?;
    }
    ocr.queue.spawn_sweeper();
    let mut wit = WitConfig::new(["dev"]);
    wit.api_url = std::env::var("WIT_API_URL").unwrap_or_else(|_| "http://127.0.0.1:9804".into());
    let transcription = Transcription::new(vec![("ar".into(), wit)], &slots).await?;
    #[cfg(feature = "tinyasr")]
    if let Some(cache) = opt_path("TINYASR_MODEL_CACHE") {
        transcription.initialize_tinyasr(&cache).await?;
    }
    transcription.queue.spawn_sweeper();
    let diacritization = Diacritization::unavailable(&slots);
    if let Some(cache) = opt_path("TASHKEEL_MODEL_CACHE") {
        diacritization.initialize(&cache, runtime).await?;
    }
    diacritization.queue.spawn_sweeper();
    let port: u16 = std::env::var("MOCK_SITE_PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(3204);
    // The example serves the same app assets as the normal binary. Topcoat's bundler
    // accepts binary targets, so load that bundle beside the examples directory.
    let executable = std::env::current_exe()?;
    let assets = AssetBundle::load_dir(
        executable
            .parent()
            .context("example directory")?
            .join("../assets"),
    )?;
    let router = app::router(
        None,
        transcription.clone(),
        ocr.clone(),
        diacritization.clone(),
        assets,
    )?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    topcoat::serve_until(
        listener,
        RouterService::new(router).shutdown_timeout(Duration::from_secs(1)),
        async {
            let _ = tokio::signal::ctrl_c().await;
            tokio::join!(
                transcription.queue.shutdown(Duration::ZERO),
                ocr.queue.shutdown(Duration::ZERO),
                diacritization.queue.shutdown(Duration::ZERO)
            );
        },
    )
    .await?;
    drive.assert_clean();
    Ok(())
}
