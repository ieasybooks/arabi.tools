//! Load the image's verified `TinyASR` cache before accepting uploads.

use std::path::Path;

use anyhow::{Context, ensure};
use tafrigh::models::file_sha256;
use tafrigh_tinyasr::{TinyAsrConfig, TinyAsrRecognizer};

const CHECKSUMS: &str = include_str!("../../../deploy/tinyasr.sha256");

pub(super) async fn load(cache: &Path) -> anyhow::Result<TinyAsrRecognizer> {
    let directory = cache.join("tinyasr");
    // Tafrigh can download a replacement on a cache miss. Require the immutable
    // layout from the build, without mutable downloader receipts, before loading.
    tokio::task::spawn_blocking(move || {
        for line in CHECKSUMS.lines() {
            let (digest, name) = line.split_once("  ").context("invalid TinyASR manifest")?;
            ensure!(
                !directory
                    .join(format!("{name}.tafrigh.json"))
                    .try_exists()?
                    && file_sha256(&directory.join(name))? == digest,
                "invalid packaged TinyASR model {name}"
            );
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(TinyAsrRecognizer::load(TinyAsrConfig {
        model_dir: Some(cache.to_owned()),
        threads: 1,
    })
    .await?)
}
