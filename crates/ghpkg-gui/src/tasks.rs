//! Async Tokio-bridged operations for [`GhpkgWorkbench`].

use ghpkg_core::{
    AppPaths, BuildEvent, BuildPhase, BuildPlan, BuildRunner, InspectRequest, RegenerateOutcome,
    RepoId, TrackRequest, TrackedPackage, TrackingMode,
};
use gpui_kit::{Context, Window};
use tokio::sync::{mpsc, watch};

use crate::runtime::notify_tray_state;
use crate::state::{ActiveModal, OmniBarMode};
use crate::workbench::GhpkgWorkbench;

enum UiBuildMsg {
    Event(BuildEvent),
    Done {
        repo_id: RepoId,
        ok: bool,
        summary: String,
    },
}

impl GhpkgWorkbench {
    pub(crate) fn trigger_omni_inspect(
        &mut self,
        repo_id: RepoId,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.run_inspection(repo_id, None, cx);
    }

    pub(crate) fn reinspect_omni_mode(
        &mut self,
        repo_id: RepoId,
        mode: TrackingMode,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.run_inspection(repo_id, Some(mode), cx);
    }

    fn run_inspection(
        &mut self,
        repo_id: RepoId,
        mode: Option<TrackingMode>,
        cx: &mut Context<'_, Self>,
    ) {
        self.omni = OmniBarMode::Inspecting {
            repo_id: repo_id.clone(),
        };
        cx.notify();

        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let req = InspectRequest {
                repo_id,
                mode,
                include_prereleases: false,
                asset_pattern: None,
            };
            let _ = tx.send(service.inspect(&req).await).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some(res) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    match res {
                        Ok(inspection) => {
                            if let Some(rel) = inspection.release.clone() {
                                wb.cached_releases
                                    .insert(inspection.repo_info.id.clone(), rel);
                            }
                            wb.omni.finish_inspection(inspection);
                        }
                        Err(err) => {
                            if let OmniBarMode::Inspecting { repo_id } = &wb.omni {
                                wb.omni = OmniBarMode::InspectError {
                                    repo_id: repo_id.clone(),
                                    message: err.to_string(),
                                };
                            }
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn track_from_omni(
        &mut self,
        build_after: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let OmniBarMode::InspectResult {
            inspection,
            selected_candidate_id,
            mode_override,
        } = &self.omni
        else {
            return;
        };
        let req = TrackRequest {
            inspect: InspectRequest {
                repo_id: inspection.repo_info.id.clone(),
                mode: Some(*mode_override),
                include_prereleases: false,
                asset_pattern: None,
            },
            candidate_id: selected_candidate_id.clone(),
            force_pkgbuild: false,
        };
        self.dismiss_omni(window, cx);

        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let _ = tx.send(service.add_or_update(&req).await).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some(res) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    match res {
                        Ok(pkg) => {
                            let id = pkg.id.clone();
                            wb.refresh_registry();
                            wb.selected_repo = Some(id.clone());
                            wb.reload_selected_pkgbuild();
                            if build_after {
                                wb.prepare_build_for(&id, cx);
                            }
                        }
                        Err(err) => {
                            wb.console.is_open = true;
                            wb.console
                                .push_log(format!("ERROR: failed to track repo: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn start_update_check(&mut self, cx: &mut Context<'_, Self>) {
        if self.is_checking {
            return;
        }
        self.is_checking = true;
        cx.notify();

        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let _ = tx.send(service.check_updates(None).await).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some(res) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    wb.is_checking = false;
                    match res {
                        Ok(report) => {
                            wb.rate_limit = report.rate_limit;
                            wb.last_checked = Some(report.checked_at);
                            wb.refresh_registry();
                            let count = u32::try_from(report.update_count).unwrap_or(u32::MAX);
                            notify_tray_state(&wb.rt, count);
                            if !report.errors.is_empty() {
                                wb.console.is_open = true;
                                for err in report.errors {
                                    wb.console
                                        .push_log(format!("WARNING: {}: {}", err.id, err.message));
                                }
                            }
                        }
                        Err(err) => {
                            wb.console.is_open = true;
                            wb.console
                                .push_log(format!("ERROR: update check failed: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn prepare_build_for(&mut self, repo_id: &RepoId, cx: &mut Context<'_, Self>) {
        if self.console.is_busy() {
            return;
        }
        let Some(pkg) = self.packages.iter().find(|p| &p.id == repo_id).cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let runner = BuildRunner::new(paths);
            let _ = tx.send(runner.prepare_plan(&pkg).await).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some(res) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    match res {
                        Ok(plan) => wb.modal = ActiveModal::ConfirmBuild(Box::new(plan)),
                        Err(err) => {
                            wb.console.is_open = true;
                            wb.console
                                .push_log(format!("ERROR: failed to prepare build: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn execute_build_plan(&mut self, plan: BuildPlan, cx: &mut Context<'_, Self>) {
        let repo_id = plan.repo_id.clone();
        self.run_serial_build_queue(&[repo_id], Some(plan), cx);
    }

    pub(crate) fn start_update_all(&mut self, cx: &mut Context<'_, Self>) {
        if self.console.is_busy() {
            return;
        }
        let ids: Vec<RepoId> = self
            .packages
            .iter()
            .filter(|p| p.update_available)
            .map(|p| p.id.clone())
            .collect();
        if !ids.is_empty() {
            self.run_serial_build_queue(&ids, None, cx);
        }
    }

    fn run_serial_build_queue(
        &mut self,
        repo_ids: &[RepoId],
        first_plan: Option<BuildPlan>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(first_id) = repo_ids.first().cloned() else {
            return;
        };
        let rest: Vec<RepoId> = repo_ids.iter().skip(1).cloned().collect();
        self.console.start_job(first_id.clone(), rest);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.cancel_tx = Some(cancel_tx);
        cx.notify();

        let paths = self.paths.clone();
        let service = self.service.clone();
        let pkgs: Vec<TrackedPackage> = repo_ids
            .iter()
            .filter_map(|id| self.packages.iter().find(|p| &p.id == id).cloned())
            .collect();
        let (ev_tx, mut ev_rx) = mpsc::channel::<UiBuildMsg>(128);

        self.rt.spawn(run_build_queue_task(
            paths, service, pkgs, first_id, first_plan, cancel_rx, ev_tx,
        ));

        cx.spawn(async move |this, cx| {
            while let Some(msg) = ev_rx.recv().await {
                let keep = this
                    .update(cx, |wb, cx| {
                        match msg {
                            UiBuildMsg::Event(ev) => wb.console.apply_event(ev),
                            UiBuildMsg::Done {
                                repo_id,
                                ok,
                                summary,
                            } => {
                                wb.cancel_tx = None;
                                wb.console.finish_job(repo_id, ok, summary);
                                wb.refresh_registry();
                                let count = u32::try_from(wb.update_count()).unwrap_or(u32::MAX);
                                notify_tray_state(&wb.rt, count);
                            }
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn cancel_active_build(&mut self, cx: &mut Context<'_, Self>) {
        if self.console.can_cancel()
            && let Some(tx) = &self.cancel_tx
        {
            let _ = tx.send(true);
            self.console
                .push_log("Cancellation requested...".to_owned());
            cx.notify();
        }
    }

    pub(crate) fn regenerate_pkgbuild(
        &mut self,
        repo_id: RepoId,
        force: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let res = service.regenerate(&repo_id, force).await;
            let _ = tx.send((repo_id, res)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some((repo_id, res)) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    match res {
                        Ok(RegenerateOutcome::Regenerated { .. }) => {
                            wb.refresh_registry();
                            wb.reload_selected_pkgbuild();
                        }
                        Ok(RegenerateOutcome::CustomConflict { unified_diff, .. }) => {
                            wb.modal = ActiveModal::CustomPkgbuildDiff {
                                repo_id,
                                unified_diff,
                            };
                        }
                        Ok(_) => {}
                        Err(err) => {
                            wb.console.is_open = true;
                            wb.console
                                .push_log(format!("ERROR: regenerate failed: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn switch_mode(
        &mut self,
        repo_id: RepoId,
        mode: TrackingMode,
        cx: &mut Context<'_, Self>,
    ) {
        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let _ = tx.send(service.set_mode(&repo_id, mode).await).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some(res) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    match res {
                        Ok(_) => {
                            wb.refresh_registry();
                            wb.reload_selected_pkgbuild();
                        }
                        Err(err) => {
                            wb.console.is_open = true;
                            wb.console
                                .push_log(format!("ERROR: mode switch failed: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn execute_remove(
        &mut self,
        repo_id: RepoId,
        also_uninstall: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let installed_pkgname = self
            .packages
            .iter()
            .find(|p| p.id == repo_id)
            .and_then(|p| {
                p.installed_pkgname
                    .clone()
                    .or_else(|| p.installed_version.as_ref().map(|_| p.pkgname.clone()))
            });
        let uninstall_target = if also_uninstall {
            installed_pkgname
        } else {
            None
        };
        if uninstall_target.is_some() && self.console.is_busy() {
            return;
        }
        if let Some(pkgname) = &uninstall_target {
            self.console.is_open = true;
            self.console.push_log(format!(
                "=== Uninstalling {pkgname} ({repo_id}) via pacman -Rs ==="
            ));
            cx.notify();
        }
        let service = self.service.clone();
        let paths = self.paths.clone();
        let (ev_tx, mut ev_rx) = mpsc::channel::<UiBuildMsg>(64);
        self.rt.spawn(run_remove_task(
            paths,
            service,
            repo_id,
            uninstall_target,
            ev_tx,
        ));

        cx.spawn(async move |this, cx| {
            while let Some(msg) = ev_rx.recv().await {
                let keep = this
                    .update(cx, |wb, cx| {
                        apply_remove_msg(wb, msg);
                        cx.notify();
                    })
                    .is_ok();
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn fetch_release_notes(&mut self, repo_id: RepoId, cx: &mut Context<'_, Self>) {
        let service = self.service.clone();
        let (tx, mut rx) = mpsc::channel(1);
        self.rt.spawn(async move {
            let req = InspectRequest {
                repo_id: repo_id.clone(),
                mode: Some(TrackingMode::Release),
                include_prereleases: false,
                asset_pattern: None,
            };
            let _ = tx.send((repo_id, service.inspect(&req).await)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Some((repo_id, res)) = rx.recv().await {
                let _ = this.update(cx, |wb, cx| {
                    if let Ok(insp) = res
                        && let Some(rel) = insp.release
                    {
                        wb.cached_releases.insert(repo_id, rel);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

async fn run_build_queue_task(
    paths: AppPaths,
    service: std::sync::Arc<ghpkg_core::GhpkgService>,
    pkgs: Vec<TrackedPackage>,
    first_id: RepoId,
    first_plan: Option<BuildPlan>,
    mut cancel_watch: watch::Receiver<bool>,
    ev_tx: mpsc::Sender<UiBuildMsg>,
) {
    let runner = BuildRunner::new(paths);
    let mut artifacts = Vec::new();

    for (idx, pkg) in pkgs.iter().enumerate() {
        let plan_res = if idx == 0
            && let Some(p) = first_plan.clone()
        {
            Ok(p)
        } else {
            runner.prepare_plan(pkg).await
        };
        let plan = match plan_res {
            Ok(p) => p,
            Err(err) => {
                send_done(&ev_tx, pkg.id.clone(), false, format!("Plan failed: {err}")).await;
                return;
            }
        };
        match build_one_forwarded(&runner, &plan, &mut cancel_watch, &ev_tx).await {
            Ok(mut built) => artifacts.append(&mut built),
            Err(err) => {
                send_done(&ev_tx, pkg.id.clone(), false, err.to_string()).await;
                return;
            }
        }
    }

    let (itx, irx) = mpsc::channel::<BuildEvent>(32);
    let fwd = spawn_forwarder(ev_tx.clone(), irx);
    let install_res = runner.install_artifacts(&artifacts, &itx).await;
    drop(itx);
    let _ = fwd.await;

    match install_res {
        Ok(()) => {
            let _ = ev_tx
                .send(UiBuildMsg::Event(BuildEvent::PhaseChanged(
                    BuildPhase::SyncingState,
                )))
                .await;
            let ids: Vec<RepoId> = pkgs.iter().map(|p| p.id.clone()).collect();
            let _ = service.sync_installed_packages(&ids).await;
            let _ = ev_tx
                .send(UiBuildMsg::Event(BuildEvent::PhaseChanged(
                    BuildPhase::Succeeded,
                )))
                .await;
            let msg = format!("Installed {} package(s)", pkgs.len());
            send_done(&ev_tx, first_id, true, msg).await;
        }
        Err(err) => {
            send_done(&ev_tx, first_id, false, format!("Install failed: {err}")).await;
        }
    }
}

async fn run_remove_task(
    paths: AppPaths,
    service: std::sync::Arc<ghpkg_core::GhpkgService>,
    repo_id: RepoId,
    uninstall_target: Option<String>,
    ev_tx: mpsc::Sender<UiBuildMsg>,
) {
    if let Some(pkgname) = &uninstall_target {
        let (btx, brx) = mpsc::channel::<BuildEvent>(64);
        let fwd = spawn_forwarder(ev_tx.clone(), brx);
        let res = BuildRunner::new(paths)
            .uninstall_package_with_events(pkgname, &btx)
            .await;
        drop(btx);
        let _ = fwd.await;
        if let Err(err) = res {
            send_done(&ev_tx, repo_id, false, format!("remove failed: {err}")).await;
            return;
        }
    }
    match service.remove_tracking(&repo_id) {
        Ok(_) => {
            let summary = uninstall_target.map_or_else(
                || format!("Removed tracking for {repo_id}"),
                |pkg| format!("Uninstalled {pkg} and removed {repo_id}"),
            );
            send_done(&ev_tx, repo_id, true, summary).await;
        }
        Err(err) => send_done(&ev_tx, repo_id, false, format!("remove failed: {err}")).await,
    }
}

fn apply_remove_msg(wb: &mut crate::workbench::GhpkgWorkbench, msg: UiBuildMsg) {
    match msg {
        UiBuildMsg::Event(ev) => wb.console.apply_event(ev),
        UiBuildMsg::Done {
            ok: true, summary, ..
        } => {
            wb.console.push_log(format!("=== {summary} ==="));
            wb.refresh_registry();
            wb.ensure_valid_selection();
            let count = u32::try_from(wb.update_count()).unwrap_or(u32::MAX);
            notify_tray_state(&wb.rt, count);
        }
        UiBuildMsg::Done {
            ok: false, summary, ..
        } => {
            wb.console.is_open = true;
            wb.console.push_log(format!("ERROR: {summary}"));
        }
    }
}

async fn build_one_forwarded(
    runner: &BuildRunner,
    plan: &BuildPlan,
    cancel_watch: &mut watch::Receiver<bool>,
    ev_tx: &mpsc::Sender<UiBuildMsg>,
) -> Result<Vec<std::path::PathBuf>, ghpkg_core::CoreError> {
    let (btx, mut brx) = mpsc::channel::<BuildEvent>(64);
    let fwd_tx = ev_tx.clone();
    let forward = tokio::spawn(async move {
        while let Some(ev) = brx.recv().await {
            let _ = fwd_tx.send(UiBuildMsg::Event(ev)).await;
        }
    });
    let res = runner.build_only(plan, &btx, cancel_watch).await;
    drop(btx);
    let _ = forward.await;
    res
}

fn spawn_forwarder(
    ev_tx: mpsc::Sender<UiBuildMsg>,
    mut rx: mpsc::Receiver<BuildEvent>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            let _ = ev_tx.send(UiBuildMsg::Event(ev)).await;
        }
    })
}

async fn send_done(ev_tx: &mpsc::Sender<UiBuildMsg>, repo_id: RepoId, ok: bool, summary: String) {
    let _ = ev_tx
        .send(UiBuildMsg::Done {
            repo_id,
            ok,
            summary,
        })
        .await;
}
