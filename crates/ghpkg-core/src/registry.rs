//! Advisory-locked, atomically persisted package registry (`registry.json`).

use std::fs::{self, File, OpenOptions};

use serde::{Deserialize, Serialize};

use crate::config::write_atomic_bytes;
use crate::domain::{RepoId, TrackedPackage};
use crate::error::CoreError;
use crate::paths::AppPaths;

/// Current supported `registry.json` schema version.
pub const REGISTRY_SCHEMA_VERSION: u32 = 1;

/// Machine-managed state of all **Tracked Packages**.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    /// On-disk schema version (`1`).
    pub schema_version: u32,
    /// RFC 3339 UTC timestamp of the most recent update check.
    #[serde(default)]
    pub last_check: Option<String>,
    /// All tracked GitHub repositories.
    #[serde(default)]
    pub packages: Vec<TrackedPackage>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            schema_version: REGISTRY_SCHEMA_VERSION,
            last_check: None,
            packages: Vec::new(),
        }
    }
}

impl Registry {
    /// Finds a tracked package by case-insensitive `owner/repo` match.
    pub fn find(&self, id: &RepoId) -> Option<&TrackedPackage> {
        self.packages
            .iter()
            .find(|pkg| pkg.id.eq_ignore_ascii_case(id.as_str()))
    }

    /// Inserts or replaces a tracked package matching `entry.id`.
    pub fn upsert(&mut self, entry: TrackedPackage) {
        if let Some(existing) = self
            .packages
            .iter_mut()
            .find(|pkg| pkg.id.eq_ignore_ascii_case(entry.id.as_str()))
        {
            *existing = entry;
        } else {
            self.packages.push(entry);
        }
    }

    /// Removes a tracked package by ID, returning `true` if one was removed.
    pub fn remove(&mut self, id: &RepoId) -> bool {
        let before = self.packages.len();
        self.packages
            .retain(|pkg| !pkg.id.eq_ignore_ascii_case(id.as_str()));
        self.packages.len() != before
    }
}

/// Safe multi-process handle for reading and mutating `registry.json`.
#[derive(Debug, Clone)]
pub struct RegistryStore {
    paths: AppPaths,
}

impl RegistryStore {
    /// Creates a store backed by `paths`.
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    /// Loads `registry.json` under a shared advisory lock on `registry.lock`.
    pub fn load(&self) -> Result<Registry, CoreError> {
        let lock = self.open_lock_file()?;
        lock.lock_shared().map_err(|source| CoreError::Io {
            path: self.paths.registry_lock_file(),
            source,
        })?;
        self.load_unlocked()
    }

    /// Acquires an exclusive advisory lock, loads the registry, applies `mutator`, and writes
    /// atomically via same-directory temp file + `sync_all` + `fs::rename`.
    pub fn mutate<T, F>(&self, mutator: F) -> Result<T, CoreError>
    where
        F: FnOnce(&mut Registry) -> T,
    {
        let lock = self.open_lock_file()?;
        lock.lock().map_err(|source| CoreError::Io {
            path: self.paths.registry_lock_file(),
            source,
        })?;

        let mut registry = self.load_unlocked()?;
        let output = mutator(&mut registry);
        registry.schema_version = REGISTRY_SCHEMA_VERSION;
        self.save_unlocked(&registry)?;
        Ok(output)
    }

    fn open_lock_file(&self) -> Result<File, CoreError> {
        let data_dir = self.paths.data_dir();
        fs::create_dir_all(data_dir).map_err(|source| CoreError::Io {
            path: data_dir.to_path_buf(),
            source,
        })?;
        let lock_path = self.paths.registry_lock_file();
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|source| CoreError::Io {
                path: lock_path,
                source,
            })
    }

    fn load_unlocked(&self) -> Result<Registry, CoreError> {
        let path = self.paths.registry_file();
        if !path.exists() {
            return Ok(Registry::default());
        }
        let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io {
            path: path.clone(),
            source,
        })?;
        let registry: Registry =
            serde_json::from_str(&raw).map_err(|source| CoreError::RegistryJson {
                path: path.clone(),
                source,
            })?;
        if registry.schema_version > REGISTRY_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                found: registry.schema_version,
                supported: REGISTRY_SCHEMA_VERSION,
            });
        }
        Ok(registry)
    }

    fn save_unlocked(&self, registry: &Registry) -> Result<(), CoreError> {
        let path = self.paths.registry_file();
        let mut json =
            serde_json::to_vec_pretty(registry).map_err(|source| CoreError::RegistryJson {
                path: path.clone(),
                source,
            })?;
        json.push(b'\n');
        write_atomic_bytes(&path, &json)
    }
}
