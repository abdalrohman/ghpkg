//! Session D-Bus single-instance IPC for `ghpkg tray`, `ghpkg-gui`, and `ghpkg` CLI.

use std::collections::HashMap;

use tokio::sync::mpsc;
use zbus::connection::Builder as ConnectionBuilder;
use zbus::fdo::RequestNameFlags;
use zbus::names::WellKnownName;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, interface};

use crate::error::DesktopError;
use crate::{APP_ID, ActivationIntent, GUI_BUS_NAME};

const APP_OBJECT_PATH: &str = "/io/github/abdalrohman/ghpkg";
const GUI_OBJECT_PATH: &str = "/io/github/abdalrohman/ghpkg/Gui";

/// Events delivered to the resident `ghpkg tray` daemon over session D-Bus.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DaemonEvent {
    /// Activate or open `ghpkg-gui` with an optional Wayland activation token.
    Activate {
        /// Desired workbench view/target.
        intent: ActivationIntent,
        /// Optional `xdg_activation_v1` token.
        activation_token: Option<String>,
    },
    /// Run an update check (optionally notifying on new updates).
    CheckNow {
        /// Send desktop notification if new updates are found.
        notify: bool,
    },
    /// Refresh the tray badge count after GUI/CLI modified state.
    StateChanged {
        /// Current count of packages with available updates.
        update_count: u32,
    },
    /// Exit the daemon gracefully.
    Quit,
}

struct DaemonAppInterface {
    tx: mpsc::UnboundedSender<DaemonEvent>,
}

#[interface(name = "org.freedesktop.Application")]
impl DaemonAppInterface {
    #[allow(
        clippy::needless_pass_by_value,
        reason = "zbus interface deserializes owned D-Bus dict arguments"
    )]
    fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        let _ = self.tx.send(DaemonEvent::Activate {
            intent: ActivationIntent::OpenMain,
            activation_token: extract_activation_token(&platform_data),
        });
    }
}

struct DaemonControlInterface {
    tx: mpsc::UnboundedSender<DaemonEvent>,
}

#[interface(name = "io.github.abdalrohman.ghpkg.Daemon")]
impl DaemonControlInterface {
    fn check_now(&self, notify: bool) {
        let _ = self.tx.send(DaemonEvent::CheckNow { notify });
    }

    fn open_with_intent(&self, intent: &str, activation_token: &str) {
        let parsed = match intent {
            "updates" => ActivationIntent::ReviewUpdates,
            other if other.starts_with("pkg:") => {
                ActivationIntent::OpenPackage(other.trim_start_matches("pkg:").to_owned())
            }
            _ => ActivationIntent::OpenMain,
        };
        let token = if activation_token.trim().is_empty() {
            None
        } else {
            Some(activation_token.to_owned())
        };
        let _ = self.tx.send(DaemonEvent::Activate {
            intent: parsed,
            activation_token: token,
        });
    }

    fn notify_state_changed(&self, update_count: u32) {
        let _ = self.tx.send(DaemonEvent::StateChanged { update_count });
    }

    fn quit(&self) {
        let _ = self.tx.send(DaemonEvent::Quit);
    }
}

#[zbus::proxy(
    interface = "io.github.abdalrohman.ghpkg.Daemon",
    default_service = "io.github.abdalrohman.ghpkg",
    default_path = "/io/github/abdalrohman/ghpkg"
)]
trait DaemonControl {
    fn check_now(&self, notify: bool) -> zbus::Result<()>;
    fn open_with_intent(&self, intent: &str, activation_token: &str) -> zbus::Result<()>;
    fn notify_state_changed(&self, update_count: u32) -> zbus::Result<()>;
    fn quit(&self) -> zbus::Result<()>;
}

struct GuiFocusInterface {
    tx: mpsc::UnboundedSender<(ActivationIntent, Option<String>)>,
}

#[interface(name = "org.freedesktop.Application")]
impl GuiFocusInterface {
    #[allow(
        clippy::needless_pass_by_value,
        reason = "zbus interface deserializes owned D-Bus dict arguments"
    )]
    fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        let _ = self.tx.send((
            ActivationIntent::OpenMain,
            extract_activation_token(&platform_data),
        ));
    }
}

#[zbus::proxy(
    interface = "org.freedesktop.Application",
    default_service = "io.github.abdalrohman.ghpkg.Gui",
    default_path = "/io/github/abdalrohman/ghpkg/Gui"
)]
trait FreedesktopApp {
    fn activate(&self, platform_data: HashMap<&str, zbus::zvariant::Value<'_>>)
    -> zbus::Result<()>;
}

/// Claims `io.github.abdalrohman.ghpkg` (`DoNotQueue`) for the tray daemon.
pub async fn start_daemon_bus()
-> Result<(Connection, mpsc::UnboundedReceiver<DaemonEvent>), DesktopError> {
    let (tx, rx) = mpsc::unbounded_channel();
    let conn = ConnectionBuilder::session()?
        .serve_at(APP_OBJECT_PATH, DaemonAppInterface { tx: tx.clone() })?
        .serve_at(APP_OBJECT_PATH, DaemonControlInterface { tx })?
        .build()
        .await?;

    let bus_name = WellKnownName::try_from(APP_ID).map_err(|err| DesktopError::InvalidBusName {
        message: err.to_string(),
    })?;
    let reply = conn
        .request_name_with_flags(bus_name, RequestNameFlags::DoNotQueue.into())
        .await?;
    if !matches!(reply, zbus::fdo::RequestNameReply::PrimaryOwner) {
        return Err(DesktopError::AlreadyRunning {
            name: APP_ID.to_owned(),
        });
    }
    Ok((conn, rx))
}

/// Claims `io.github.abdalrohman.ghpkg.Gui` (`DoNotQueue`) for the workbench window.
pub async fn start_gui_bus() -> Result<
    (
        Connection,
        mpsc::UnboundedReceiver<(ActivationIntent, Option<String>)>,
    ),
    DesktopError,
> {
    let (tx, rx) = mpsc::unbounded_channel();
    let conn = ConnectionBuilder::session()?
        .serve_at(GUI_OBJECT_PATH, GuiFocusInterface { tx })?
        .build()
        .await?;
    let bus_name =
        WellKnownName::try_from(GUI_BUS_NAME).map_err(|err| DesktopError::InvalidBusName {
            message: err.to_string(),
        })?;
    let reply = conn
        .request_name_with_flags(bus_name, RequestNameFlags::DoNotQueue.into())
        .await?;
    if !matches!(reply, zbus::fdo::RequestNameReply::PrimaryOwner) {
        return Err(DesktopError::AlreadyRunning {
            name: GUI_BUS_NAME.to_owned(),
        });
    }
    Ok((conn, rx))
}

/// Attempts to focus an already-running `ghpkg-gui` instance over D-Bus.
pub async fn try_focus_running_gui(activation_token: Option<&str>) -> bool {
    let Ok(conn) = Connection::session().await else {
        return false;
    };
    let Ok(proxy) = FreedesktopAppProxy::new(&conn).await else {
        return false;
    };
    let mut data = HashMap::new();
    if let Some(tok) = activation_token.filter(|s| !s.is_empty()) {
        data.insert("activation-token", zbus::zvariant::Value::from(tok));
    }
    proxy.activate(data).await.is_ok()
}

/// Lightweight client used by `ghpkg` CLI and `ghpkg-gui` to reach a live `ghpkg tray` daemon.
#[derive(Debug, Clone)]
pub struct DaemonClient {
    connection: Connection,
}

impl DaemonClient {
    /// Connects to the user's D-Bus session bus.
    pub async fn connect() -> Result<Self, DesktopError> {
        let connection = Connection::session().await?;
        Ok(Self { connection })
    }

    /// Requests the running daemon to perform an update check.
    pub async fn check_now(&self, notify: bool) -> bool {
        let Ok(proxy) = DaemonControlProxy::new(&self.connection).await else {
            return false;
        };
        proxy.check_now(notify).await.is_ok()
    }

    /// Requests the running daemon to open `ghpkg-gui` with an intent and optional token.
    pub async fn open_with_intent(
        &self,
        intent: &ActivationIntent,
        activation_token: Option<&str>,
    ) -> bool {
        let Ok(proxy) = DaemonControlProxy::new(&self.connection).await else {
            return false;
        };
        let intent_str = match intent {
            ActivationIntent::OpenMain => "main".to_owned(),
            ActivationIntent::ReviewUpdates => "updates".to_owned(),
            ActivationIntent::OpenPackage(id) => format!("pkg:{id}"),
        };
        proxy
            .open_with_intent(&intent_str, activation_token.unwrap_or(""))
            .await
            .is_ok()
    }

    /// Notifies the running daemon of a new update count so the tray badge refreshes immediately.
    pub async fn notify_state_changed(&self, update_count: u32) {
        if let Ok(proxy) = DaemonControlProxy::new(&self.connection).await {
            let _ = proxy.notify_state_changed(update_count).await;
        }
    }
}

fn extract_activation_token(platform_data: &HashMap<String, OwnedValue>) -> Option<String> {
    platform_data
        .get("activation-token")
        .or_else(|| platform_data.get("desktop-startup-id"))
        .and_then(|val| <&str>::try_from(val).ok())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
