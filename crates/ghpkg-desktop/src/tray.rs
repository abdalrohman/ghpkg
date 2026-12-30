//! `StatusNotifierItem` system tray powered by pure-Rust `ksni`.

use ksni::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use tokio::sync::mpsc;

use crate::error::DesktopError;
use crate::icon::{TRAY_ICON_SIZE, render_tray_pixmap};
use crate::{APP_ID, APP_NAME, TrayVisualState};

/// Event emitted when the user interacts with the system tray icon or `DBusMenu`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayCommand {
    /// Open or focus the main `ghpkg-gui` workbench window.
    Open {
        /// Optional Wayland `xdg_activation_v1` token supplied by the tray host.
        activation_token: Option<String>,
    },
    /// Trigger an immediate update check.
    CheckUpdates,
    /// Open `ghpkg-gui` focused on pending updates.
    UpdateAll {
        /// Optional Wayland `xdg_activation_v1` token supplied by the tray host.
        activation_token: Option<String>,
    },
    /// Shut down the resident tray daemon.
    Quit,
}

#[derive(Debug)]
struct GhpkgTray {
    state: TrayVisualState,
    tx: mpsc::UnboundedSender<TrayCommand>,
}

impl ksni::Tray for GhpkgTray {
    fn id(&self) -> String {
        APP_ID.to_owned()
    }

    fn title(&self) -> String {
        APP_NAME.to_owned()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::SystemServices
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let size = i32::try_from(TRAY_ICON_SIZE).unwrap_or(24);
        vec![ksni::Icon {
            width: size,
            height: size,
            data: render_tray_pixmap(self.state),
        }]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: APP_NAME.to_owned(),
            description: self.state.tooltip(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(TrayCommand::Open {
            activation_token: None,
        });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let update_count = match self.state {
            TrayVisualState::UpdatesAvailable { count } => count,
            _ => 0,
        };
        let update_label = if update_count > 0 {
            format!("Update All ({update_count})")
        } else {
            "Update All".to_owned()
        };

        vec![
            MenuItem::Standard(StandardItem {
                label: self.state.tooltip(),
                enabled: false,
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Open ghpkg".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayCommand::Open {
                        activation_token: None,
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Check for Updates".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayCommand::CheckUpdates);
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: update_label,
                enabled: update_count > 0,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayCommand::UpdateAll {
                        activation_token: None,
                    });
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Quit".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayCommand::Quit);
                }),
                ..Default::default()
            }),
        ]
    }
}

/// Handle to a running `StatusNotifierItem` tray icon.
pub struct TrayController {
    handle: ksni::Handle<GhpkgTray>,
}

impl std::fmt::Debug for TrayController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayController").finish_non_exhaustive()
    }
}

impl TrayController {
    /// Spawns the `ksni` tray icon onto the current Tokio runtime.
    pub async fn spawn(
        initial_state: TrayVisualState,
    ) -> Result<(Self, mpsc::UnboundedReceiver<TrayCommand>), DesktopError> {
        let (tx, rx) = mpsc::unbounded_channel();
        let tray = GhpkgTray {
            state: initial_state,
            tx,
        };
        let handle = tray
            .assume_sni_available(true)
            .spawn()
            .await
            .map_err(|err| DesktopError::Tray {
                message: err.to_string(),
            })?;
        Ok((Self { handle }, rx))
    }

    /// Updates the displayed icon pixmap, tooltip, and menu status line.
    pub async fn update_state(&self, next: TrayVisualState) {
        let _ = self
            .handle
            .update(move |tray| {
                tray.state = next;
            })
            .await;
    }

    /// Shuts down the tray icon cleanly.
    pub async fn shutdown(&self) {
        self.handle.shutdown().await;
    }
}
