//! Dotfile-friendly TOML configuration (`~/.config/ghpkg/config.toml`).

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Visual theme preference for the desktop workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ThemeMode {
    /// Follow the desktop portal `color-scheme` setting.
    #[default]
    System,
    /// Always use the dark Arch Prism Forge theme.
    Dark,
    /// Always use the light Arch Prism Forge theme.
    Light,
}

/// User configuration stored at `~/.config/ghpkg/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Theme selection (`system`, `dark`, or `light`).
    pub theme: ThemeMode,
    /// Keep the tray active when closing the main GUI window.
    pub close_to_tray: bool,
    /// Interval in minutes between automatic update checks.
    pub auto_check_interval_minutes: u32,
    /// Send desktop notifications when new updates are detected.
    pub notify_on_update: bool,
    /// Perform an optional, non-blocking AUR RPC lookup during repo inspection.
    pub aur_collision_check: bool,
    /// Maximum concurrent GitHub API requests during update checks.
    pub max_concurrent_checks: u16,
    /// Preferred editor command override (falls back to `$EDITOR`).
    pub editor: Option<String>,
    /// Preferred terminal emulator override (falls back to `$TERMINAL`).
    pub terminal: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            close_to_tray: true,
            auto_check_interval_minutes: 120,
            notify_on_update: true,
            aur_collision_check: true,
            max_concurrent_checks: 6,
            editor: None,
            terminal: None,
        }
    }
}

impl AppConfig {
    /// Loads configuration from `path`, returning defaults if the file does not exist yet.
    pub fn load_or_default(path: &Path) -> Result<Self, CoreError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        toml::from_str(&text).map_err(|err| CoreError::Config {
            path: path.to_path_buf(),
            message: err.to_string(),
        })
    }

    /// Writes configuration atomically to `path` via same-directory temp file + `sync_all`.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        let rendered = toml::to_string_pretty(self).map_err(|err| CoreError::Config {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        write_atomic_bytes(path, rendered.as_bytes())
    }
}

pub(crate) fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("ghpkg"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);

    let mut file = File::create(&tmp_path).map_err(|source| CoreError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    file.write_all(bytes).map_err(|source| CoreError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    file.sync_all().map_err(|source| CoreError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    drop(file);

    fs::rename(&tmp_path, path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })
}
