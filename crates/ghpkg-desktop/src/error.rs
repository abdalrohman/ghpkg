//! Error types for `ghpkg-desktop`.

use thiserror::Error;

/// Recoverable error returned by `ghpkg-desktop` tray, notification, or D-Bus operations.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DesktopError {
    /// Failed to register or update the `StatusNotifierItem` tray icon.
    #[error("system tray error: {message}")]
    Tray {
        /// Human-readable error message.
        message: String,
    },

    /// D-Bus session bus operation failed.
    #[error("dbus error: {source}")]
    Dbus {
        /// Underlying `zbus` error.
        #[from]
        source: zbus::Error,
    },

    /// D-Bus well-known name could not be claimed because another instance owns it.
    #[error("another instance already owns {name}")]
    AlreadyRunning {
        /// Well-known D-Bus name.
        name: String,
    },

    /// Configured D-Bus well-known name failed validation.
    #[error("invalid dbus name: {message}")]
    InvalidBusName {
        /// Underlying validation error message.
        message: String,
    },
}
