//! Resident `StatusNotifierItem` tray daemon, D-Bus notification helper, and `ghpkg open`.

use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use ghpkg_core::{AppConfig, GhpkgService};
use ghpkg_desktop::{
    ActivationIntent, DaemonClient, DaemonEvent, Notifier, TrayCommand, TrayController,
    TrayVisualState, start_daemon_bus, try_focus_running_gui,
};

/// Runs the lightweight `ghpkg tray` resident daemon (`ksni` + session D-Bus).
pub(crate) async fn run_tray(service: GhpkgService, config: AppConfig) -> Result<()> {
    let (conn, mut bus_rx) = start_daemon_bus()
        .await
        .context("failed to claim tray daemon D-Bus name")?;
    let initial_updates = count_updates(&service).unwrap_or(0);
    let initial_state = state_from_count(initial_updates);
    let (tray, mut tray_rx) = TrayController::spawn(initial_state)
        .await
        .context("failed to start StatusNotifierItem tray icon")?;
    let notifier = Notifier::new(conn);

    let interval_mins = config.auto_check_interval_minutes.max(15);
    let mut ticker = tokio::time::interval(Duration::from_secs(u64::from(interval_mins) * 60));
    ticker.tick().await;
    let mut last_notif_id: u32 = 0;

    loop {
        tokio::select! {
            Some(cmd) = tray_rx.recv() => {
                match cmd {
                    TrayCommand::Open { activation_token } => {
                        spawn_or_focus_gui(&ActivationIntent::OpenMain, activation_token.as_deref()).await;
                    }
                    TrayCommand::UpdateAll { activation_token } => {
                        spawn_or_focus_gui(&ActivationIntent::ReviewUpdates, activation_token.as_deref()).await;
                    }
                    TrayCommand::CheckUpdates => {
                        last_notif_id = perform_check(&service, &tray, &notifier, last_notif_id, config.notify_on_update).await;
                    }
                    TrayCommand::Quit => break,
                    _ => {}
                }
            }
            Some(ev) = bus_rx.recv() => {
                match ev {
                    DaemonEvent::Activate { intent, activation_token } => {
                        spawn_or_focus_gui(&intent, activation_token.as_deref()).await;
                    }
                    DaemonEvent::CheckNow { notify } => {
                        last_notif_id = perform_check(&service, &tray, &notifier, last_notif_id, notify).await;
                    }
                    DaemonEvent::StateChanged { update_count } => {
                        tray.update_state(state_from_count(update_count)).await;
                    }
                    DaemonEvent::Quit => break,
                    _ => {}
                }
            }
            _ = ticker.tick() => {
                last_notif_id = perform_check(&service, &tray, &notifier, last_notif_id, config.notify_on_update).await;
            }
        }
    }

    tray.shutdown().await;
    Ok(())
}

/// Opens or focuses `ghpkg-gui`, forwarding `XDG_ACTIVATION_TOKEN` when present.
pub(crate) async fn run_open(updates_only: bool) -> Result<()> {
    let token = std::env::var("XDG_ACTIVATION_TOKEN")
        .ok()
        .filter(|s| !s.is_empty());
    let intent = if updates_only {
        ActivationIntent::ReviewUpdates
    } else {
        ActivationIntent::OpenMain
    };

    if try_focus_running_gui(token.as_deref()).await {
        return Ok(());
    }
    if let Ok(client) = DaemonClient::connect().await
        && client.open_with_intent(&intent, token.as_deref()).await
    {
        return Ok(());
    }
    spawn_gui(&intent, token.as_deref())
}

/// Attempts to delegate `ghpkg check --notify` to a live tray daemon; returns `true` if handled.
pub(crate) async fn try_delegate_check(notify: bool) -> bool {
    let Ok(client) = DaemonClient::connect().await else {
        return false;
    };
    client.check_now(notify).await
}

/// Sends a coalesced freedesktop notification directly when running `check --notify` headlessly.
pub(crate) async fn send_headless_notification(count: u32) {
    if count > 0 {
        let (summary, body) = format_update_notification(count);
        let _ = Notifier::send_one_shot(&summary, &body).await;
    }
}

async fn perform_check(
    service: &GhpkgService,
    tray: &TrayController,
    notifier: &Notifier,
    replaces_id: u32,
    notify: bool,
) -> u32 {
    tray.update_state(TrayVisualState::Checking).await;
    let Ok(report) = service.check_updates(None).await else {
        tray.update_state(TrayVisualState::Error).await;
        return replaces_id;
    };

    let count = u32::try_from(report.update_count).unwrap_or(u32::MAX);
    tray.update_state(if !report.errors.is_empty() && count == 0 {
        TrayVisualState::Error
    } else {
        state_from_count(count)
    })
    .await;

    if notify && count > 0 {
        let (summary, body) = format_update_notification(count);
        if let Ok(id) = notifier
            .send_update_notification(replaces_id, &summary, &body)
            .await
        {
            return id;
        }
    }
    replaces_id
}

async fn spawn_or_focus_gui(intent: &ActivationIntent, token: Option<&str>) {
    if !try_focus_running_gui(token).await {
        let _ = spawn_gui(intent, token);
    }
}

fn spawn_gui(intent: &ActivationIntent, token: Option<&str>) -> Result<()> {
    let mut cmd = Command::new("ghpkg-gui");
    if matches!(intent, ActivationIntent::ReviewUpdates) {
        cmd.arg("--updates");
    } else if let ActivationIntent::OpenPackage(id) = intent {
        cmd.args(["--package", id]);
    }
    if let Some(tok) = token.filter(|s| !s.is_empty()) {
        cmd.env("XDG_ACTIVATION_TOKEN", tok);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to spawn ghpkg-gui")?;
    Ok(())
}

fn count_updates(service: &GhpkgService) -> Option<u32> {
    let reg = service.store().load().ok()?;
    let n = reg.packages.iter().filter(|p| p.update_available).count();
    u32::try_from(n).ok()
}

fn state_from_count(count: u32) -> TrayVisualState {
    if count > 0 {
        TrayVisualState::UpdatesAvailable { count }
    } else {
        TrayVisualState::Idle
    }
}

fn format_update_notification(count: u32) -> (String, String) {
    if count == 1 {
        (
            "GitHub Update Ready".to_owned(),
            "1 tracked package has an update available to review.".to_owned(),
        )
    } else {
        (
            format!("GitHub Updates Ready ({count})"),
            format!("{count} tracked packages have updates available to review."),
        )
    }
}
