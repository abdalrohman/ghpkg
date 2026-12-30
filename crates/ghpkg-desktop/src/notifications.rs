//! Direct `org.freedesktop.Notifications` proxy via `zbus`.
//!
//! Avoids pulling `libdbus` C bindings and supports coalesced `replaces_id` updates and
//! Wayland `ActivationToken` correlation.

use std::collections::HashMap;

use zbus::Connection;
use zbus::zvariant::Value;

use crate::error::DesktopError;
use crate::{APP_ID, APP_NAME};

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait FreedesktopNotifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
}

/// Interactive desktop notification client backed by a shared `zbus::Connection`.
#[derive(Debug, Clone)]
pub struct Notifier {
    connection: Connection,
}

impl Notifier {
    /// Creates a notifier over an existing session bus connection.
    pub fn new(connection: Connection) -> Self {
        Self { connection }
    }

    /// Sends (or replaces) a coalesced update notification, returning its notification ID.
    pub async fn send_update_notification(
        &self,
        replaces_id: u32,
        summary: &str,
        body: &str,
    ) -> Result<u32, DesktopError> {
        let proxy = FreedesktopNotificationsProxy::new(&self.connection).await?;
        let supports_actions = proxy
            .get_capabilities()
            .await
            .is_ok_and(|caps| caps.iter().any(|c| c == "actions"));

        let actions = if supports_actions {
            vec!["default", "Open ghpkg", "review_updates", "Review & Update"]
        } else {
            Vec::new()
        };

        let mut hints = HashMap::new();
        hints.insert("desktop-entry", Value::from(APP_ID));

        let id = proxy
            .notify(
                APP_NAME,
                replaces_id,
                APP_ID,
                summary,
                body,
                actions,
                hints,
                8_000,
            )
            .await?;
        Ok(id)
    }

    /// Connects to the session bus and sends a single one-shot update notification.
    pub async fn send_one_shot(summary: &str, body: &str) -> Result<u32, DesktopError> {
        let connection = Connection::session().await?;
        Self::new(connection)
            .send_update_notification(0, summary, body)
            .await
    }
}
