//! Shared Tokio runtime bridge and D-Bus single-instance coordination for `ghpkg-gui`.

use std::any::Any;
use std::future::Future;
use std::sync::Arc;

use anyhow::{Context, Result};
use ghpkg_desktop::{
    ActivationIntent, DaemonClient, DesktopError, start_gui_bus, try_focus_running_gui,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc;

/// Dedicated multi-threaded Tokio runtime shared by async backend calls in GPUI.
#[derive(Debug, Clone)]
pub struct GuiRuntime {
    runtime: Arc<Runtime>,
}

impl GuiRuntime {
    /// Builds the shared Tokio runtime.
    pub fn new() -> Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("ghpkg-tokio")
            .build()
            .context("failed to initialize Tokio runtime")?;
        Ok(Self {
            runtime: Arc::new(runtime),
        })
    }

    /// Executes a future synchronously on the Tokio runtime (used at startup only).
    pub fn block_on<F: Future>(&self, fut: F) -> F::Output {
        self.runtime.block_on(fut)
    }

    /// Spawns a background task on the Tokio runtime without blocking the UI thread.
    pub fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        drop(self.runtime.spawn(fut));
    }
}

/// Active D-Bus single-instance registration kept alive for the window lifetime.
pub struct GuiBusGuard {
    /// Opaque D-Bus connection handle held until the workbench is dropped.
    pub keep_alive: Box<dyn Any + Send + Sync>,
    /// Incoming focus/activation requests forwarded from `ghpkg tray` or `ghpkg open`.
    pub focus_rx: mpsc::UnboundedReceiver<(ActivationIntent, Option<String>)>,
}

/// Attempts to focus an already-running `ghpkg-gui` instance; returns `true` if handled.
pub fn try_focus_existing(rt: &GuiRuntime) -> bool {
    let token = std::env::var("XDG_ACTIVATION_TOKEN")
        .ok()
        .filter(|s| !s.is_empty());
    rt.block_on(try_focus_running_gui(token.as_deref()))
}

/// Claims `io.github.abdalrohman.ghpkg.Gui` on session D-Bus if available.
///
/// Session D-Bus failures are non-fatal so the workbench still launches in minimal environments.
pub fn claim_gui_bus(rt: &GuiRuntime) -> Option<GuiBusGuard> {
    match rt.block_on(start_gui_bus()) {
        Ok((conn, focus_rx)) => Some(GuiBusGuard {
            keep_alive: Box::new(conn),
            focus_rx,
        }),
        Err(DesktopError::AlreadyRunning { name }) => {
            eprintln!("ghpkg-gui: D-Bus name {name} is already owned");
            None
        }
        Err(err) => {
            eprintln!("ghpkg-gui: session D-Bus unavailable ({err}); continuing without IPC");
            None
        }
    }
}

/// Notifies a live `ghpkg tray` daemon of the latest update count.
pub fn notify_tray_state(rt: &GuiRuntime, update_count: u32) {
    rt.spawn(async move {
        if let Ok(client) = DaemonClient::connect().await {
            client.notify_state_changed(update_count).await;
        }
    });
}
