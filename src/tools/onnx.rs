//! Process-wide dynamically loaded ONNX Runtime environment shared by local models.
//!
//! `ort` permits only one environment per process lifetime. Initializing it here lets both
//! diacritization (`tashkeel`) and local OCR (`waraqa`) create independent CPU sessions on the
//! same runtime without colliding regardless of startup order.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, bail};
use ort::environment::Environment;

static RUNTIME: Mutex<Option<(PathBuf, Environment)>> = Mutex::new(None);

/// Returns the process-wide `ort` environment, loading ONNX Runtime once on first call.
///
/// Resolves the shared library in the same order as `tashkeel` and `waraqa`: explicit
/// `runtime_path`, then `ORT_DYLIB_PATH`, then a library beside the current executable, then on
/// Linux the bare platform library name.
pub(crate) fn environment(runtime_path: Option<&Path>) -> anyhow::Result<Environment> {
    let library_name = format!(
        "{}onnxruntime{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let requested = runtime_path
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("ORT_DYLIB_PATH")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            let executable = std::env::current_exe().ok()?;
            let adjacent = executable.parent()?.join(&library_name);
            adjacent.is_file().then_some(adjacent)
        });
    let requested = resolve_runtime_path(requested, &library_name)?;
    let mut loaded = RUNTIME.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((previous, environment)) = loaded.as_ref() {
        if previous != &requested {
            bail!(
                "ONNX Runtime is already initialized from {}; cannot switch to {} in the same process",
                previous.display(),
                requested.display()
            );
        }
        return Ok(environment.clone());
    }
    let environment = ort::init_from(&requested)
        .with_context(|| format!("loading ONNX Runtime from {}", requested.display()))?
        .build()
        .context("initializing ONNX Runtime environment")?;
    *loaded = Some((requested, environment.clone()));
    Ok(environment)
}

fn resolve_runtime_path(requested: Option<PathBuf>, library_name: &str) -> anyhow::Result<PathBuf> {
    if let Some(path) = requested {
        return path
            .canonicalize()
            .with_context(|| format!("cannot resolve ONNX Runtime library {}", path.display()));
    }
    if cfg!(windows) {
        bail!(
            "Windows requires onnxruntime.dll beside the executable, or an explicit library path through ORT_DYLIB_PATH"
        );
    }
    if cfg!(target_os = "macos") {
        bail!(
            "macOS requires libonnxruntime.dylib beside the executable, or an explicit library path through ORT_DYLIB_PATH"
        );
    }
    Ok(library_name.into())
}

#[cfg(test)]
mod tests {
    use super::resolve_runtime_path;

    #[test]
    fn configured_runtime_paths_must_exist() {
        let dir = tempfile::tempdir().unwrap();
        assert!(resolve_runtime_path(Some(dir.path().join("missing.so")), "lib").is_err());
        let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        assert_eq!(
            resolve_runtime_path(Some(file.path().to_owned()), "lib").unwrap(),
            file.path().canonicalize().unwrap()
        );
    }
}
