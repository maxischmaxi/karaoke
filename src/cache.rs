use std::path::PathBuf;

use directories::ProjectDirs;
use hf_hub::api::tokio::{Api, ApiBuilder, ApiError};
use thiserror::Error;
use tracing::debug;

const CACHE_ENV_OVERRIDE: &str = "KARAOKE_CACHE_DIR";

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("cannot determine project cache directory")]
    NoCacheDir,
    #[error("I/O error creating cache directory: {0}")]
    Io(#[from] std::io::Error),
    #[error("HuggingFace Hub error: {0}")]
    Hub(#[from] ApiError),
}

/// Resolve the root cache directory for this tool.
///
/// Honors `KARAOKE_CACHE_DIR` if set, otherwise falls back to:
/// - Linux:   `~/.cache/karaoke/`
/// - macOS:   `~/Library/Caches/dev.karaoke.karaoke/`
/// - Windows: `%LOCALAPPDATA%/karaoke/karaoke/cache/`
pub fn cache_root() -> Result<PathBuf, CacheError> {
    let root = if let Some(override_dir) = std::env::var_os(CACHE_ENV_OVERRIDE) {
        PathBuf::from(override_dir)
    } else {
        ProjectDirs::from("dev", "karaoke", "karaoke")
            .ok_or(CacheError::NoCacheDir)?
            .cache_dir()
            .to_path_buf()
    };
    std::fs::create_dir_all(&root)?;
    Ok(root)
}

pub fn hf_cache_dir() -> Result<PathBuf, CacheError> {
    let p = cache_root()?.join("hf");
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

/// Thin wrapper around the HuggingFace Hub API pointing at our cache dir.
pub struct ModelCache {
    api: Api,
}

impl ModelCache {
    pub fn new() -> Result<Self, CacheError> {
        let cache_dir = hf_cache_dir()?;
        debug!(cache_dir = %cache_dir.display(), "initialising HuggingFace cache");
        let api = ApiBuilder::new()
            .with_cache_dir(cache_dir)
            .with_progress(true)
            .build()?;
        Ok(Self { api })
    }

    /// Fetch (or return cached) a single file from a model repository.
    /// Returns the path inside the HF snapshot directory.
    pub async fn get(&self, repo: &str, file: &str) -> Result<PathBuf, CacheError> {
        let r = self.api.model(repo.to_string());
        let path = r.get(file).await?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_root_uses_override_env() {
        let tmp = std::env::temp_dir().join(format!("karaoke-cache-test-{}", std::process::id()));
        // Avoid polluting other tests in the same process.
        let prev = std::env::var_os(CACHE_ENV_OVERRIDE);
        // SAFETY: single-threaded test, mutating env is sound here.
        unsafe { std::env::set_var(CACHE_ENV_OVERRIDE, &tmp) };
        let root = cache_root().unwrap();
        assert_eq!(root, tmp);
        assert!(root.exists());
        std::fs::remove_dir_all(&tmp).ok();
        // SAFETY: see above.
        unsafe {
            match prev {
                Some(v) => std::env::set_var(CACHE_ENV_OVERRIDE, v),
                None => std::env::remove_var(CACHE_ENV_OVERRIDE),
            }
        }
    }
}
