//! Primary `GhpkgWorkbench` entity wiring state machines, shortcuts, and GPUI rendering.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::Arc;

use ghpkg_core::pkgbuild::{detect_pkgbuild_state, unified_diff};
use ghpkg_core::{
    AppConfig, AppPaths, GhpkgService, GitHubClient, PackageOverrides, PkgbuildSyncState,
    RateLimitStatus, ReleaseInfo, RepoId, ThemeMode, TrackedPackage,
};
use ghpkg_desktop::{ActivationIntent, SystemColorScheme};
use gpui_kit::component::ResizableState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, FocusHandle, Focusable, Subscription, Window};
use tokio::sync::{mpsc, watch};

use crate::runtime::{GuiBusGuard, GuiRuntime};
use crate::state::{
    ActiveModal, BuildConsoleState, InspectorTab, OmniBarMode, PackagePkgbuildView, RailSection,
    SettingsDraft, SidebarFilter,
};
use crate::theme::WorkbenchPalette;

/// Startup dependencies bundled for [`GhpkgWorkbench::new`].
pub struct StartupContext {
    /// Resolved XDG directory layout.
    pub paths: AppPaths,
    /// Loaded user configuration.
    pub config: AppConfig,
    /// Portal color-scheme preference.
    pub portal_scheme: SystemColorScheme,
    /// Shared Tokio runtime bridge.
    pub rt: GuiRuntime,
    /// Pre-initialized GitHub API client.
    pub github: GitHubClient,
    /// Start filtered to pending updates (`--updates`).
    pub updates_only: bool,
    /// Preselected repository (`--package`).
    pub initial_package: Option<String>,
    /// Optional single-instance D-Bus guard keeping the session name owned.
    pub bus: Option<GuiBusGuard>,
}

/// Root GPUI view entity for the `ghpkg` desktop workbench.
pub struct GhpkgWorkbench {
    pub(crate) paths: AppPaths,
    pub(crate) config: AppConfig,
    pub(crate) portal_scheme: SystemColorScheme,
    pub(crate) palette: WorkbenchPalette,
    pub(crate) rt: GuiRuntime,
    pub(crate) service: Arc<GhpkgService>,
    pub(crate) packages: Vec<TrackedPackage>,
    pub(crate) custom_repos: BTreeSet<RepoId>,
    pub(crate) selected_repo: Option<RepoId>,
    pub(crate) omni: OmniBarMode,
    pub(crate) active_rail: RailSection,
    pub(crate) sidebar_filter: SidebarFilter,
    pub(crate) inspector_tab: InspectorTab,
    pub(crate) modal: ActiveModal,
    pub(crate) console: BuildConsoleState,
    pub(crate) sidebar_resize_state: Entity<ResizableState>,
    pub(crate) console_resize_state: Entity<ResizableState>,
    pub(crate) pkgbuild_view: PackagePkgbuildView,
    pub(crate) cached_releases: BTreeMap<RepoId, ReleaseInfo>,
    pub(crate) rate_limit: Option<RateLimitStatus>,
    pub(crate) last_checked: Option<String>,
    pub(crate) is_checking: bool,
    pub(crate) allow_force_close: bool,
    pub(crate) cancel_tx: Option<watch::Sender<bool>>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) omni_input: Entity<InputState>,
    pub(crate) settings_interval_input: Entity<InputState>,
    pub(crate) settings_editor_input: Entity<InputState>,
    pub(crate) settings_terminal_input: Entity<InputState>,
    pub(crate) override_depends_input: Entity<InputState>,
    pub(crate) override_makedepends_input: Entity<InputState>,
    pub(crate) override_flags_input: Entity<InputState>,
    _bus_keep_alive: Option<Box<dyn Any + Send + Sync>>,
    _subscriptions: Vec<Subscription>,
}

impl GhpkgWorkbench {
    /// Initializes the workbench entity from [`StartupContext`].
    pub fn new(startup: StartupContext, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let palette = WorkbenchPalette::resolve(startup.config.theme, startup.portal_scheme);
        palette.apply_component_theme(Some(window), cx);

        let rate_limit = startup.github.latest_rate_limit();
        let service = Arc::new(GhpkgService::new(
            startup.paths.clone(),
            startup.config.clone(),
            startup.github,
        ));
        let (packages, custom_repos, last_checked) =
            load_registry_snapshot(&startup.paths, &service);

        let sidebar_filter = if startup.updates_only {
            SidebarFilter::Updates
        } else {
            SidebarFilter::All
        };
        let selected_repo =
            resolve_initial_selection(&packages, startup.initial_package.as_deref());

        let omni_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter tracked packages or paste GitHub URL...")
        });
        let sidebar_resize_state = cx.new(|_| ResizableState::default());
        let console_resize_state = cx.new(|_| ResizableState::default());
        let settings_interval_input = cx.new(|cx| InputState::new(window, cx));
        let settings_editor_input = cx.new(|cx| InputState::new(window, cx));
        let settings_terminal_input = cx.new(|cx| InputState::new(window, cx));
        let override_depends_input = cx.new(|cx| InputState::new(window, cx));
        let override_makedepends_input = cx.new(|cx| InputState::new(window, cx));
        let override_flags_input = cx.new(|cx| InputState::new(window, cx));

        let sub = cx.subscribe_in(&omni_input, window, Self::on_omni_input_event);
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let (bus_keep_alive, focus_rx) = match startup.bus {
            Some(guard) => (Some(guard.keep_alive), Some(guard.focus_rx)),
            None => (None, None),
        };

        let mut wb = Self {
            paths: startup.paths,
            config: startup.config,
            portal_scheme: startup.portal_scheme,
            palette,
            rt: startup.rt,
            service,
            packages,
            custom_repos,
            selected_repo,
            omni: OmniBarMode::default(),
            active_rail: RailSection::Packages,
            sidebar_filter,
            inspector_tab: InspectorTab::Overview,
            modal: ActiveModal::None,
            console: BuildConsoleState::default(),
            sidebar_resize_state,
            console_resize_state,
            pkgbuild_view: PackagePkgbuildView::default(),
            cached_releases: BTreeMap::new(),
            rate_limit,
            last_checked,
            is_checking: false,
            allow_force_close: false,
            cancel_tx: None,
            focus_handle,
            omni_input,
            settings_interval_input,
            settings_editor_input,
            settings_terminal_input,
            override_depends_input,
            override_makedepends_input,
            override_flags_input,
            _bus_keep_alive: bus_keep_alive,
            _subscriptions: vec![sub],
        };
        wb.reload_selected_pkgbuild();
        wb.sync_settings_inputs(window, cx);
        if let Some(rx) = focus_rx {
            Self::start_focus_watcher(rx, window, cx);
        }
        wb
    }

    /// Returns `true` if closing the window is allowed immediately.
    pub fn should_close_window(&mut self, cx: &mut Context<'_, Self>) -> bool {
        if self.allow_force_close || self.console.can_close_window_immediately() {
            return true;
        }
        self.modal = ActiveModal::ConfirmCloseWhileBuilding;
        cx.notify();
        false
    }

    pub(crate) fn update_count(&self) -> usize {
        self.packages.iter().filter(|p| p.update_available).count()
    }

    pub(crate) fn is_custom_pkgbuild(&self, id: &RepoId) -> bool {
        self.custom_repos.contains(id)
    }

    pub(crate) fn filtered_packages(&self) -> Vec<&TrackedPackage> {
        let q = self.omni.filter_query();
        self.packages
            .iter()
            .filter(|pkg| {
                self.sidebar_filter
                    .matches(pkg, self.is_custom_pkgbuild(&pkg.id), q)
            })
            .collect()
    }

    pub(crate) fn selected_package(&self) -> Option<&TrackedPackage> {
        let id = self.selected_repo.as_ref()?;
        self.packages.iter().find(|p| &p.id == id)
    }

    pub(crate) fn ensure_valid_selection(&mut self) {
        let visible = self.filtered_packages();
        let still_visible = self
            .selected_repo
            .as_ref()
            .is_some_and(|id| visible.iter().any(|p| &p.id == id));
        if !still_visible {
            self.selected_repo = visible.first().map(|p| p.id.clone());
            self.reload_selected_pkgbuild();
        }
    }

    pub(crate) fn select_package(&mut self, repo_id: RepoId, cx: &mut Context<'_, Self>) {
        if self.selected_repo.as_ref() != Some(&repo_id) {
            self.selected_repo = Some(repo_id);
            self.pkgbuild_view.overrides_open = false;
            self.reload_selected_pkgbuild();
            cx.notify();
        }
    }

    pub(crate) fn set_inspector_tab(&mut self, tab: InspectorTab, cx: &mut Context<'_, Self>) {
        self.inspector_tab = tab;
        if tab == InspectorTab::Pkgbuild {
            self.reload_selected_pkgbuild();
        }
        cx.notify();
    }

    pub(crate) fn dismiss_omni(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.omni.dismiss();
        self.omni_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn select_omni_candidate(
        &mut self,
        candidate_id: String,
        cx: &mut Context<'_, Self>,
    ) {
        if let OmniBarMode::InspectResult {
            selected_candidate_id,
            ..
        } = &mut self.omni
        {
            *selected_candidate_id = Some(candidate_id);
            cx.notify();
        }
    }

    pub(crate) fn open_remove_modal(&mut self, repo_id: RepoId, cx: &mut Context<'_, Self>) {
        let installed_pkgname = self
            .packages
            .iter()
            .find(|p| p.id == repo_id)
            .and_then(|p| {
                p.installed_pkgname
                    .clone()
                    .or_else(|| p.installed_version.as_ref().map(|_| p.pkgname.clone()))
            });
        let also_uninstall = installed_pkgname.is_some();
        self.modal = ActiveModal::ConfirmRemove {
            repo_id,
            installed_pkgname,
            also_uninstall,
        };
        cx.notify();
    }

    pub(crate) fn toggle_overrides(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pkgbuild_view.overrides_open = !self.pkgbuild_view.overrides_open;
        if self.pkgbuild_view.overrides_open
            && let Some(pkg) = self.selected_package().cloned()
        {
            let deps = pkg.overrides.extra_depends.join(", ");
            let make = pkg.overrides.extra_makedepends.join(", ");
            let flags = pkg.overrides.extra_build_flags.join(" ");
            self.override_depends_input
                .update(cx, |s, cx| s.set_value(deps, window, cx));
            self.override_makedepends_input
                .update(cx, |s, cx| s.set_value(make, window, cx));
            self.override_flags_input
                .update(cx, |s, cx| s.set_value(flags, window, cx));
        }
        cx.notify();
    }

    pub(crate) fn save_overrides(&mut self, repo_id: &RepoId, cx: &mut Context<'_, Self>) {
        let parse_csv = |raw: String| -> Vec<String> {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let extra_depends = parse_csv(self.override_depends_input.read(cx).value().to_string());
        let extra_makedepends =
            parse_csv(self.override_makedepends_input.read(cx).value().to_string());
        let extra_build_flags: Vec<String> = self
            .override_flags_input
            .read(cx)
            .value()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let overrides = PackageOverrides {
            extra_depends,
            extra_makedepends,
            extra_build_flags,
        };
        let res = self.service.store().mutate(|reg| {
            if let Some(pkg) = reg.packages.iter_mut().find(|p| &p.id == repo_id) {
                pkg.overrides = overrides;
            }
        });
        match res {
            Ok(()) => {
                self.refresh_registry();
                self.pkgbuild_view.overrides_open = false;
            }
            Err(err) => {
                self.console.is_open = true;
                self.console
                    .push_log(format!("ERROR: failed to save overrides: {err}"));
            }
        }
        cx.notify();
    }

    pub(crate) fn open_settings(&mut self, cx: &mut Context<'_, Self>) {
        self.modal = ActiveModal::Settings(SettingsDraft::from_config(&self.config));
        cx.notify();
    }

    pub(crate) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let next = if self.palette.is_dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.config.theme = next;
        if let Err(err) = self.config.save_atomic(&self.paths.config_file()) {
            self.console.is_open = true;
            self.console
                .push_log(format!("ERROR: failed to save theme: {err}"));
        }
        self.palette = WorkbenchPalette::resolve(self.config.theme, self.portal_scheme);
        self.palette.apply_component_theme(Some(window), cx);
        cx.notify();
    }

    pub(crate) fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.should_close_window(cx) {
            window.remove_window();
            cx.quit();
        }
    }

    pub(crate) fn select_rail_section(
        &mut self,
        section: RailSection,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.active_rail = section;
        match section {
            RailSection::Packages => {}
            RailSection::Discover => {
                self.omni_input.update(cx, |s, cx| s.focus(window, cx));
            }
            RailSection::Queue | RailSection::Logs => {
                self.console.is_open = true;
            }
        }
        cx.notify();
    }

    pub(crate) fn save_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let ActiveModal::Settings(mut draft) = std::mem::take(&mut self.modal) else {
            return;
        };
        draft.auto_check_interval_minutes =
            self.settings_interval_input.read(cx).value().to_string();
        draft.editor = self.settings_editor_input.read(cx).value().to_string();
        draft.terminal = self.settings_terminal_input.read(cx).value().to_string();

        let updated = draft.into_config(&self.config);
        if let Err(err) = updated.save_atomic(&self.paths.config_file()) {
            self.console.is_open = true;
            self.console
                .push_log(format!("ERROR: failed to save config: {err}"));
        } else {
            self.config = updated;
            self.palette = WorkbenchPalette::resolve(self.config.theme, self.portal_scheme);
            self.palette.apply_component_theme(Some(window), cx);
        }
        cx.notify();
    }

    pub(crate) fn refresh_registry(&mut self) {
        let (pkgs, custom, last) = load_registry_snapshot(&self.paths, &self.service);
        self.packages = pkgs;
        self.custom_repos = custom;
        if last.is_some() {
            self.last_checked = last;
        }
        self.ensure_valid_selection();
    }

    pub(crate) fn reload_selected_pkgbuild(&mut self) {
        let Some(pkg) = self.selected_package() else {
            self.pkgbuild_view = PackagePkgbuildView::default();
            return;
        };
        let pb_path = self.paths.pkgbuild_file(&pkg.id);
        let gen_path = self.paths.generated_pkgbuild_file(&pkg.id);
        let sync_state = detect_pkgbuild_state(&pb_path, pkg.generated_pkgbuild_sha256.as_deref());
        let content = fs::read_to_string(&pb_path).unwrap_or_default();
        let diff = if sync_state == PkgbuildSyncState::CustomModified
            && let Ok(generated) = fs::read_to_string(&gen_path)
            && generated != content
        {
            Some(unified_diff(&generated, &content))
        } else {
            None
        };
        self.pkgbuild_view = PackagePkgbuildView {
            content,
            sync_state,
            diff,
            overrides_open: self.pkgbuild_view.overrides_open,
        };
    }

    fn sync_settings_inputs(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let interval = self.config.auto_check_interval_minutes.to_string();
        let editor = self.config.editor.clone().unwrap_or_default();
        let terminal = self.config.terminal.clone().unwrap_or_default();
        self.settings_interval_input
            .update(cx, |s, cx| s.set_value(interval, window, cx));
        self.settings_editor_input
            .update(cx, |s, cx| s.set_value(editor, window, cx));
        self.settings_terminal_input
            .update(cx, |s, cx| s.set_value(terminal, window, cx));
    }

    fn on_omni_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            InputEvent::Change => {
                let query = state.read(cx).value().to_string();
                self.omni.on_query_changed(query);
                self.ensure_valid_selection();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(repo_id) = self.omni.ready_repo().cloned() {
                    self.trigger_omni_inspect(repo_id, window, cx);
                }
            }
            _ => {}
        }
    }

    fn start_focus_watcher(
        mut rx: mpsc::UnboundedReceiver<(ActivationIntent, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            while let Some((intent, _token)) = rx.recv().await {
                let _ = handle.update(cx, |_, window, _cx| {
                    window.activate_window();
                });
                let _ = this.update(cx, |wb, cx| {
                    match intent {
                        ActivationIntent::ReviewUpdates => {
                            wb.sidebar_filter = SidebarFilter::Updates;
                            wb.ensure_valid_selection();
                        }
                        ActivationIntent::OpenPackage(raw) => {
                            if let Ok(id) = raw.parse::<RepoId>() {
                                wb.selected_repo = Some(id);
                                wb.reload_selected_pkgbuild();
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn step_selection(&mut self, delta: isize, cx: &mut Context<'_, Self>) {
        let visible = self.filtered_packages();
        if visible.is_empty() {
            return;
        }
        let current = self
            .selected_repo
            .as_ref()
            .and_then(|id| visible.iter().position(|p| &p.id == id))
            .unwrap_or(0);
        let len = isize::try_from(visible.len()).unwrap_or(isize::MAX);
        let cur = isize::try_from(current).unwrap_or(0);
        let next = (cur + delta).clamp(0, len.saturating_sub(1));
        if let Ok(idx) = usize::try_from(next)
            && let Some(pkg) = visible.get(idx)
        {
            let id = pkg.id.clone();
            self.select_package(id, cx);
        }
    }
}

fn resolve_initial_selection(
    packages: &[TrackedPackage],
    initial_package: Option<&str>,
) -> Option<RepoId> {
    initial_package
        .and_then(|raw| raw.parse::<RepoId>().ok())
        .filter(|id| packages.iter().any(|p| &p.id == id))
        .or_else(|| packages.first().map(|p| p.id.clone()))
}

fn load_registry_snapshot(
    paths: &AppPaths,
    service: &GhpkgService,
) -> (Vec<TrackedPackage>, BTreeSet<RepoId>, Option<String>) {
    let reg = service.store().load().unwrap_or_default();
    let mut custom = BTreeSet::new();
    let mut latest_check: Option<String> = None;
    for pkg in &reg.packages {
        let state = detect_pkgbuild_state(
            &paths.pkgbuild_file(&pkg.id),
            pkg.generated_pkgbuild_sha256.as_deref(),
        );
        if state == PkgbuildSyncState::CustomModified {
            custom.insert(pkg.id.clone());
        }
        if let Some(ts) = &pkg.last_checked
            && latest_check
                .as_deref()
                .is_none_or(|prev| ts.as_str() > prev)
        {
            latest_check = Some(ts.clone());
        }
    }
    (reg.packages, custom, latest_check)
}

impl Focusable for GhpkgWorkbench {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
