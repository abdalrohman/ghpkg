//! XDG-compliant filesystem paths for `ghpkg` durable data and disposable caches.

use std::env;
use std::path::{Path, PathBuf};

use crate::domain::RepoId;
use crate::error::CoreError;

const APP_DIR_NAME: &str = "ghpkg";

/// Resolved XDG directory layout separating durable state from disposable caches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
}

impl AppPaths {
    /// Constructs `AppPaths` from explicit root directories (useful for tests).
    pub fn from_roots(config: PathBuf, data: PathBuf, cache: PathBuf) -> Self {
        Self {
            config,
            data,
            cache,
        }
    }

    /// Resolves `AppPaths` from `XDG_*_HOME` environment variables with `$HOME` fallbacks.
    pub fn from_env() -> Result<Self, CoreError> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(CoreError::MissingHomeDir)?;

        let config = xdg_dir("XDG_CONFIG_HOME", &home, ".config");
        let data = xdg_dir("XDG_DATA_HOME", &home, ".local/share");
        let cache = xdg_dir("XDG_CACHE_HOME", &home, ".cache");

        Ok(Self::from_roots(config, data, cache))
    }

    /// Returns `~/.config/ghpkg`.
    pub fn config_dir(&self) -> &Path {
        &self.config
    }

    /// Returns `~/.config/ghpkg/config.toml`.
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// Returns `~/.local/share/ghpkg`.
    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    /// Returns `~/.local/share/ghpkg/registry.json`.
    pub fn registry_file(&self) -> PathBuf {
        self.data.join("registry.json")
    }

    /// Returns `~/.local/share/ghpkg/registry.lock`.
    pub fn registry_lock_file(&self) -> PathBuf {
        self.data.join("registry.lock")
    }

    /// Returns `~/.local/share/ghpkg/packages`.
    pub fn packages_dir(&self) -> PathBuf {
        self.data.join("packages")
    }

    /// Returns `~/.local/share/ghpkg/packages/<owner>__<repo>`.
    pub fn package_dir(&self, id: &RepoId) -> PathBuf {
        self.packages_dir().join(id.slug())
    }

    /// Returns the active `PKGBUILD` path for a tracked package.
    pub fn pkgbuild_file(&self, id: &RepoId) -> PathBuf {
        self.package_dir(id).join("PKGBUILD")
    }

    /// Returns the baseline generated `PKGBUILD.generated` path used for diff detection.
    pub fn generated_pkgbuild_file(&self, id: &RepoId) -> PathBuf {
        self.package_dir(id).join("PKGBUILD.generated")
    }

    /// Returns the backup `PKGBUILD.bak` path written before replacing a custom `PKGBUILD`.
    pub fn backup_pkgbuild_file(&self, id: &RepoId) -> PathBuf {
        self.package_dir(id).join("PKGBUILD.bak")
    }

    /// Returns the last build log path for a tracked package.
    pub fn last_build_log_file(&self, id: &RepoId) -> PathBuf {
        self.package_dir(id).join("last-build.log")
    }

    /// Returns `~/.cache/ghpkg`.
    pub fn cache_dir(&self) -> &Path {
        &self.cache
    }

    /// Returns `~/.cache/ghpkg/build` (`BUILDDIR`).
    pub fn build_cache_dir(&self) -> PathBuf {
        self.cache.join("build")
    }

    /// Returns `~/.cache/ghpkg/sources` (`SRCDEST`).
    pub fn sources_cache_dir(&self) -> PathBuf {
        self.cache.join("sources")
    }

    /// Returns `~/.cache/ghpkg/pkgs` (`PKGDEST`).
    pub fn pkgs_cache_dir(&self) -> PathBuf {
        self.cache.join("pkgs")
    }
}

fn xdg_dir(env_key: &str, home: &Path, fallback_rel: &str) -> PathBuf {
    let base = env::var_os(env_key)
        .filter(|val| !val.is_empty())
        .map_or_else(|| home.join(fallback_rel), PathBuf::from);
    base.join(APP_DIR_NAME)
}
