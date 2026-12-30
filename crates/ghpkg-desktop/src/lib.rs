//! Desktop integration for `ghpkg` (`StatusNotifierItem` tray, freedesktop notifications,
//! and session D-Bus single-instance IPC).
//!
//! Keeps zero GPUI or Vulkan dependencies so background tray and timer processes stay small.
//!
//! # Example
//!
//! ```
//! use ghpkg_desktop::{APP_ID, TrayVisualState};
//!
//! assert_eq!(APP_ID, "io.github.abdalrohman.ghpkg");
//! let state = TrayVisualState::UpdatesAvailable { count: 2 };
//! assert!(state.tooltip().contains('2'));
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod error;
pub mod icon;
pub mod ipc;
pub mod notifications;
pub mod portal;
pub mod tray;

pub use error::DesktopError;
pub use icon::{TRAY_ICON_SIZE, render_tray_pixmap};
pub use ipc::{DaemonClient, DaemonEvent, start_daemon_bus, start_gui_bus, try_focus_running_gui};
pub use notifications::Notifier;
pub use portal::{SystemColorScheme, read_system_color_scheme};
pub use tray::{TrayCommand, TrayController};

/// Canonical Freedesktop reverse-DNS App ID shared across Wayland, `.desktop`, D-Bus, and icons.
pub const APP_ID: &str = "io.github.abdalrohman.ghpkg";

/// D-Bus session bus well-known name claimed by the on-demand GPUI workbench window.
pub const GUI_BUS_NAME: &str = "io.github.abdalrohman.ghpkg.Gui";

/// Display and binary name for the application.
pub const APP_NAME: &str = "ghpkg";

/// Visual state rendered by the `StatusNotifierItem` system tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TrayVisualState {
    /// All tracked packages are up to date.
    #[default]
    Idle,
    /// An update check is currently in flight.
    Checking,
    /// One or more updates are ready to review and install.
    UpdatesAvailable {
        /// Number of packages with available updates.
        count: u32,
    },
    /// The latest update check failed (e.g. network or rate limit).
    Error,
}

impl TrayVisualState {
    /// Returns the human-readable tooltip and GNOME menu status line.
    pub fn tooltip(self) -> String {
        match self {
            Self::Idle => format!("{APP_NAME} — all tracked packages up to date"),
            Self::Checking => format!("{APP_NAME} — checking GitHub for updates"),
            Self::UpdatesAvailable { count: 1 } => {
                format!("{APP_NAME} — 1 update ready to install")
            }
            Self::UpdatesAvailable { count } => {
                format!("{APP_NAME} — {count} updates ready to install")
            }
            Self::Error => format!("{APP_NAME} — last update check encountered an error"),
        }
    }
}

/// Actions exposed by the system tray `DBusMenu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayMenuAction {
    /// Open or focus the main `ghpkg-gui` window.
    Open,
    /// Trigger an immediate update check.
    CheckUpdates,
    /// Open `ghpkg-gui` focused on pending updates.
    UpdateAll,
    /// Exit the tray daemon.
    Quit,
}

/// Window activation intent forwarded over session D-Bus alongside a Wayland activation token.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ActivationIntent {
    /// Present the main workbench window.
    OpenMain,
    /// Present the workbench filtered to available updates.
    ReviewUpdates,
    /// Present the workbench with a specific tracked repository selected.
    OpenPackage(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tooltip_handles_singular_and_plural_updates() {
        assert_eq!(
            TrayVisualState::UpdatesAvailable { count: 1 }.tooltip(),
            "ghpkg — 1 update ready to install"
        );
        assert_eq!(
            TrayVisualState::UpdatesAvailable { count: 3 }.tooltip(),
            "ghpkg — 3 updates ready to install"
        );
    }
}
