use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use tashkeel::{Diacritizer, InferenceOptions, Model, Progress, models};

use super::text::CHUNK_SCALARS;
use crate::tools::pool::EnginePool;

pub(super) trait Engine: Send {
    fn diacritize(
        &mut self,
        text: &str,
        progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
    ) -> tashkeel::Result<String>;
}

impl Engine for Diacritizer {
    fn diacritize(
        &mut self,
        text: &str,
        progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
    ) -> tashkeel::Result<String> {
        self.diacritize_with_progress(text, progress)
    }
}

pub(super) type DiacritizationPool = EnginePool<Model, Box<dyn Engine>>;

pub(super) fn load(
    cache_dir: PathBuf,
    runtime_path: Option<&Path>,
    limit: usize,
) -> anyhow::Result<DiacritizationPool> {
    ensure!(limit >= 2, "diacritization needs room for both models");
    let environment = crate::tools::onnx::environment(runtime_path)?;
    let pool = EnginePool::new(
        limit,
        Box::new(move |model| {
            let directory = models::model_dir(model, &cache_dir);
            models::verify(model, &directory).with_context(|| format!("verifying {model}"))?;
            let mut engine = Diacritizer::load_with_environment(
                model,
                &directory,
                InferenceOptions {
                    threads: 1,
                    chunk_size: CHUNK_SCALARS,
                    runtime_path: None,
                },
                &environment,
            )
            .with_context(|| format!("loading {model}"))?;
            // A real prediction checks runtime/model compatibility before accepting jobs.
            engine
                .diacritize("مرحبا")
                .with_context(|| format!("probing {model}"))?;
            Ok(Box::new(engine) as Box<dyn Engine>)
        }),
    );
    pool.warm(Model::Shakkelha)?;
    pool.warm(Model::Catt)?;
    Ok(pool)
}
