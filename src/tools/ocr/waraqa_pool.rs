//! Bounded pool of reusable CPU Waraqa OCR engines sharing the process-wide ONNX Runtime.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, ensure};
use image::{DynamicImage, GrayImage, Luma};
use tokio::sync::Semaphore;
use waraqa::{InferenceOptions, Model, Waraqa, models};

type LoadEngine = dyn Fn() -> anyhow::Result<Waraqa> + Send + Sync;

pub(super) struct WaraqaPool {
    pub permits: Arc<Semaphore>,
    load: Box<LoadEngine>,
    state: Mutex<State>,
    limit: usize,
}

#[derive(Default)]
struct State {
    idle: Vec<Waraqa>,
    /// Includes engines currently borrowed or being loaded.
    count: usize,
}

impl WaraqaPool {
    pub fn load(
        cache_dir: &Path,
        runtime_path: Option<&Path>,
        limit: usize,
    ) -> anyhow::Result<Self> {
        ensure!(limit >= 1, "Waraqa OCR needs room for at least one engine");
        let environment = crate::tools::onnx::environment(runtime_path)?;
        let directory = models::model_dir(Model::V1, cache_dir);
        models::verify(Model::V1, &directory).context("verifying Waraqa v1 models")?;
        let pool = Self {
            permits: Arc::new(Semaphore::new(limit)),
            load: Box::new(move || {
                models::verify(Model::V1, &directory).context("verifying Waraqa v1 models")?;
                let mut engine = Waraqa::load_with_environment(
                    Model::V1,
                    &directory,
                    InferenceOptions {
                        threads: 1,
                        runtime_path: None,
                        load_line_detector: true,
                        auto_orient: true,
                    },
                    &environment,
                )
                .context("loading Waraqa v1 ONNX sessions")?;
                // Probe both line detection and recognition before accepting any upload.
                let blank = DynamicImage::ImageLuma8(GrayImage::from_pixel(128, 128, Luma([255])));
                engine
                    .recognize_page(&blank)
                    .context("probing Waraqa v1 engine")?;
                Ok(engine)
            }),
            state: Mutex::default(),
            limit,
        };
        drop(pool.borrow()?);
        Ok(pool)
    }

    /// Called only on blocking workers while holding a pool permit (or during startup).
    pub fn borrow(&self) -> anyhow::Result<Lease<'_>> {
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(engine) = state.idle.pop() {
                return Ok(Lease {
                    pool: self,
                    engine: Some(engine),
                });
            }
            ensure!(
                state.count < self.limit,
                "all Waraqa OCR engines are occupied"
            );
            state.count += 1;
        }
        // An empty lease rolls back `count` if loading fails or panics.
        let mut lease = Lease {
            pool: self,
            engine: None,
        };
        let engine = (self.load)()?;
        lease.engine = Some(engine);
        Ok(lease)
    }
}

pub(super) struct Lease<'a> {
    pool: &'a WaraqaPool,
    engine: Option<Waraqa>,
}

impl Lease<'_> {
    pub fn engine(&mut self) -> &mut Waraqa {
        self.engine.as_mut().expect("loaded Waraqa engine")
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let mut state = self
            .pool
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(engine) = self.engine.take() {
            state.idle.push(engine);
        } else {
            state.count -= 1;
        }
    }
}
