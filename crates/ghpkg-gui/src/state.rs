//! Explicit UI state machines for the `ghpkg-gui` workbench (headless and unit-tested).

use std::collections::VecDeque;

use ghpkg_core::{
    AppConfig, BuildEvent, BuildPhase, BuildPlan, PkgbuildSyncState, RepoId, RepoInspection,
    ThemeMode, TrackedPackage, TrackingMode,
};

/// Maximum number of log lines retained in the collapsible Build Console drawer.
pub const MAX_CONSOLE_LOG_LINES: usize = 2000;

/// Explicit state machine for the unified titlebar Omni-Bar.
#[derive(Debug, Clone)]
pub enum OmniBarMode {
    /// Filtering tracked packages by plain text query.
    Filter {
        /// Current filter text.
        query: String,
    },
    /// Input parses as a GitHub repository ready for inline inspection.
    InspectReady {
        /// Parsed canonical repository ID.
        repo_id: RepoId,
    },
    /// Inspection request is currently running against GitHub / pacman / AUR.
    Inspecting {
        /// Target repository ID.
        repo_id: RepoId,
    },
    /// Inspection succeeded and inline popover is open.
    InspectResult {
        /// Full inspection snapshot.
        inspection: Box<RepoInspection>,
        /// Selected candidate ID inside the popover.
        selected_candidate_id: Option<String>,
        /// Selected tracking mode inside the popover.
        mode_override: TrackingMode,
    },
    /// Inspection failed with a human-readable error message.
    InspectError {
        /// Target repository ID.
        repo_id: RepoId,
        /// Error message displayed in the popover.
        message: String,
    },
}

impl Default for OmniBarMode {
    fn default() -> Self {
        Self::Filter {
            query: String::new(),
        }
    }
}

impl OmniBarMode {
    /// Transitions the Omni-Bar when the text field value changes.
    ///
    /// Only strings containing `/` or `github.com` are parsed as repository inspection
    /// targets so ordinary package filter queries stay in [`OmniBarMode::Filter`].
    pub fn on_query_changed(&mut self, query: String) {
        let trimmed = query.trim();
        let looks_like_repo = trimmed.contains('/') || trimmed.contains("github.com");
        if looks_like_repo && let Ok(repo_id) = trimmed.parse::<RepoId>() {
            *self = Self::InspectReady { repo_id };
            return;
        }
        *self = Self::Filter { query };
    }

    /// Returns the active package-list filter query (empty when showing an inspect popover).
    pub fn filter_query(&self) -> &str {
        match self {
            Self::Filter { query } => query.trim(),
            Self::InspectReady { .. }
            | Self::Inspecting { .. }
            | Self::InspectResult { .. }
            | Self::InspectError { .. } => "",
        }
    }

    /// Resets the Omni-Bar back to an empty filter state.
    pub fn dismiss(&mut self) {
        *self = Self::default();
    }

    /// Returns `true` when the inline inspection popover should be rendered.
    pub fn is_popover_open(&self) -> bool {
        !matches!(self, Self::Filter { .. })
    }

    /// Updates state when an inspection finishes successfully.
    pub fn finish_inspection(&mut self, inspection: RepoInspection) {
        let selected_candidate_id = inspection.recommended.as_ref().map(|c| c.id.clone());
        let mode_override = inspection.effective_mode;
        *self = Self::InspectResult {
            inspection: Box::new(inspection),
            selected_candidate_id,
            mode_override,
        };
    }

    /// Returns the target repo ID if currently ready to inspect.
    pub fn ready_repo(&self) -> Option<&RepoId> {
        match self {
            Self::InspectReady { repo_id, .. } => Some(repo_id),
            _ => None,
        }
    }
}

/// Sidebar filter pills narrowing the tracked package list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarFilter {
    /// Show every tracked package.
    #[default]
    All,
    /// Show only packages with an available update.
    Updates,
    /// Show packages tracking tagged GitHub releases.
    Releases,
    /// Show packages tracking Git branch commits.
    Git,
    /// Show packages whose `PKGBUILD` was edited outside regeneration.
    Custom,
}

impl SidebarFilter {
    /// All pills in display order.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Updates,
        Self::Releases,
        Self::Git,
        Self::Custom,
    ];

    /// Short display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Updates => "Updates",
            Self::Releases => "Releases",
            Self::Git => "Git",
            Self::Custom => "Custom",
        }
    }

    /// Returns `true` if `pkg` satisfies this filter and the Omni-Bar text query.
    pub fn matches(self, pkg: &TrackedPackage, is_custom: bool, filter_query: &str) -> bool {
        let pill_ok = match self {
            Self::All => true,
            Self::Updates => pkg.update_available,
            Self::Releases => pkg.mode == TrackingMode::Release,
            Self::Git => pkg.mode == TrackingMode::GitCommit,
            Self::Custom => is_custom,
        };
        if !pill_ok {
            return false;
        }
        let q = filter_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        pkg.id.as_str().to_ascii_lowercase().contains(&q)
            || pkg.pkgname.to_ascii_lowercase().contains(&q)
            || pkg.description.to_ascii_lowercase().contains(&q)
    }
}

/// Top-level destinations rendered in the left icon navigation rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RailSection {
    /// Tracked packages master-detail workspace.
    #[default]
    Packages,
    /// Focus Omni-Bar to inspect and add a GitHub repository URL.
    Discover,
    /// Reveal the Build Console drawer focused on queued jobs.
    Queue,
    /// Reveal the Build Console drawer for logs and history.
    Logs,
}

/// Active tab inside the right Inspector pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    /// Version, source format, checksum trust, and quick actions.
    #[default]
    Overview,
    /// Read-only `PKGBUILD`, custom diff, and collapsible `Overrides`.
    Pkgbuild,
    /// Release notes body and asset list.
    ReleaseNotes,
}

/// Editable draft of [`AppConfig`] shown inside the Settings modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsDraft {
    /// Selected visual theme.
    pub theme: ThemeMode,
    /// Keep tray daemon alive on window close.
    pub close_to_tray: bool,
    /// Periodic update check interval in minutes (string for inline editing).
    pub auto_check_interval_minutes: String,
    /// Send desktop notifications for available updates.
    pub notify_on_update: bool,
    /// Check AUR RPC during inspection.
    pub aur_collision_check: bool,
    /// Optional editor override.
    pub editor: String,
    /// Optional terminal override.
    pub terminal: String,
}

impl SettingsDraft {
    /// Creates a draft populated from the live [`AppConfig`].
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            theme: config.theme,
            close_to_tray: config.close_to_tray,
            auto_check_interval_minutes: config.auto_check_interval_minutes.to_string(),
            notify_on_update: config.notify_on_update,
            aur_collision_check: config.aur_collision_check,
            editor: config.editor.clone().unwrap_or_default(),
            terminal: config.terminal.clone().unwrap_or_default(),
        }
    }

    /// Applies valid draft values into a new [`AppConfig`] preserving untouched fields.
    pub fn into_config(self, base: &AppConfig) -> AppConfig {
        let interval = self
            .auto_check_interval_minutes
            .trim()
            .parse::<u32>()
            .ok()
            .map_or(base.auto_check_interval_minutes, |m| m.clamp(15, 1440));
        let opt = |s: String| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        };
        AppConfig {
            theme: self.theme,
            close_to_tray: self.close_to_tray,
            auto_check_interval_minutes: interval,
            notify_on_update: self.notify_on_update,
            aur_collision_check: self.aur_collision_check,
            max_concurrent_checks: base.max_concurrent_checks,
            editor: opt(self.editor),
            terminal: opt(self.terminal),
        }
    }
}

/// Single explicit modal state machine preventing stacked/conflicting dialogs.
#[derive(Debug, Clone, Default)]
pub enum ActiveModal {
    /// No modal dialog open.
    #[default]
    None,
    /// Confirm dependencies, conflicts, and checksum status before building.
    ConfirmBuild(Box<BuildPlan>),
    /// Confirm removing tracking (and optionally uninstalling via `pacman -Rs`).
    ConfirmRemove {
        /// Target repository ID.
        repo_id: RepoId,
        /// Installed Arch package name, if detected.
        installed_pkgname: Option<String>,
        /// Whether to also uninstall the Arch package.
        also_uninstall: bool,
    },
    /// Show unified diff when regenerating would overwrite a custom `PKGBUILD`.
    CustomPkgbuildDiff {
        /// Target repository ID.
        repo_id: RepoId,
        /// Unified diff comparing current edits against proposed generation.
        unified_diff: String,
    },
    /// Settings sheet editing [`AppConfig`].
    Settings(SettingsDraft),
    /// Guard dialog shown when user tries to close the window mid-build.
    ConfirmCloseWhileBuilding,
}

impl ActiveModal {
    /// Returns `true` when any modal dialog is open.
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Lifecycle state of the Build Console job runner.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BuildJobStatus {
    /// No build has run or console is idle.
    #[default]
    Idle,
    /// A build job is currently active.
    Running {
        /// Repository currently executing.
        active_repo: RepoId,
        /// Current phased build step.
        phase: BuildPhase,
        /// Remaining queued repositories waiting in serial order.
        queue: Vec<RepoId>,
    },
    /// Most recent build job completed.
    Finished {
        /// Repository that finished.
        repo_id: RepoId,
        /// True when installation succeeded.
        succeeded: bool,
        /// Short summary message.
        summary: String,
    },
}

/// State of the collapsible bottom Build Console drawer.
#[derive(Debug, Clone, Default)]
pub struct BuildConsoleState {
    /// Whether the drawer is expanded.
    pub is_open: bool,
    /// Current job lifecycle status.
    pub status: BuildJobStatus,
    /// Bounded ring buffer of log lines.
    pub log_lines: VecDeque<String>,
}

impl BuildConsoleState {
    /// Returns `true` while a build job is actively executing.
    pub fn is_busy(&self) -> bool {
        matches!(self.status, BuildJobStatus::Running { .. })
    }

    /// Returns `true` only when cancellation is safe (never during root `pacman` phases).
    pub fn can_cancel(&self) -> bool {
        match &self.status {
            BuildJobStatus::Running { phase, .. } => phase.is_cancellable(),
            BuildJobStatus::Idle | BuildJobStatus::Finished { .. } => false,
        }
    }

    /// Returns `true` if closing the GUI window immediately is safe without warning.
    pub fn can_close_window_immediately(&self) -> bool {
        !self.is_busy()
    }

    /// Begins a new serial build job and expands the console drawer.
    pub fn start_job(&mut self, active_repo: RepoId, queue: Vec<RepoId>) {
        self.is_open = true;
        self.log_lines.clear();
        self.push_log(format!("=== Starting build job for {active_repo} ==="));
        self.status = BuildJobStatus::Running {
            active_repo,
            phase: BuildPhase::ResolvingDeps,
            queue,
        };
    }

    /// Applies one [`BuildEvent`] from the background runner.
    pub fn apply_event(&mut self, event: BuildEvent) {
        match event {
            BuildEvent::PhaseChanged(phase) => {
                if let BuildJobStatus::Running { phase: current, .. } = &mut self.status {
                    *current = phase;
                }
            }
            BuildEvent::LogLine(line) => self.push_log(line),
            _ => {}
        }
    }

    /// Marks the active job finished with a summary message.
    pub fn finish_job(&mut self, repo_id: RepoId, succeeded: bool, summary: String) {
        self.push_log(format!("=== {summary} ==="));
        self.status = BuildJobStatus::Finished {
            repo_id,
            succeeded,
            summary,
        };
    }

    /// Appends one log line, evicting oldest entries past [`MAX_CONSOLE_LOG_LINES`].
    pub fn push_log(&mut self, line: String) {
        if self.log_lines.len() >= MAX_CONSOLE_LOG_LINES {
            self.log_lines.pop_front();
        }
        self.log_lines.push_back(line);
    }
}

/// Cached `PKGBUILD` contents and sync state for the currently selected package.
#[derive(Debug, Clone)]
pub struct PackagePkgbuildView {
    /// Active `PKGBUILD` file contents.
    pub content: String,
    /// Clean / custom-modified / missing classification.
    pub sync_state: PkgbuildSyncState,
    /// Optional unified diff when custom-modified against `PKGBUILD.generated`.
    pub diff: Option<String>,
    /// Whether the collapsible Overrides editor section is expanded.
    pub overrides_open: bool,
}

impl Default for PackagePkgbuildView {
    fn default() -> Self {
        Self {
            content: String::new(),
            sync_state: PkgbuildSyncState::Missing,
            diff: None,
            overrides_open: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghpkg_core::{CandidateFormat, ChecksumTrust, PackageOverrides, RepoInfo};

    fn sample_pkg(id: &str, mode: TrackingMode, update: bool) -> TrackedPackage {
        let parsed: RepoId = id.parse().expect("valid sample repo");
        TrackedPackage {
            owner: parsed.owner().to_owned(),
            repo: parsed.repo().to_owned(),
            url: format!("https://github.com/{parsed}"),
            id: parsed,
            description: "Fast CLI utility".to_owned(),
            license: Some("MIT".to_owned()),
            branch: "main".to_owned(),
            pkgname: "sample-ghpkg".to_owned(),
            installed_pkgname: Some("sample-ghpkg".to_owned()),
            installed_version: Some("1.0.0-1".to_owned()),
            installed_commit: None,
            mode,
            include_prereleases: false,
            asset_pattern: None,
            format: CandidateFormat::BinArchive,
            candidate_id: "bin".to_owned(),
            asset_name: Some("sample.tar.gz".to_owned()),
            asset_url: "https://example.com/sample.tar.gz".to_owned(),
            checksum: ChecksumTrust::Unverified,
            latest_version: Some("1.1.0".to_owned()),
            latest_tag: Some("v1.1.0".to_owned()),
            latest_commit: None,
            release_etag: None,
            commit_etag: None,
            update_available: update,
            generated_pkgbuild_sha256: None,
            last_notified_version: None,
            last_checked: None,
            overrides: PackageOverrides::default(),
        }
    }

    fn sample_inspection(id: &str) -> RepoInspection {
        let parsed: RepoId = id.parse().expect("valid repo");
        RepoInspection {
            repo_info: RepoInfo {
                html_url: format!("https://github.com/{parsed}"),
                id: parsed,
                description: "Demo".to_owned(),
                default_branch: "main".to_owned(),
                license: Some("MIT".to_owned()),
                stars: 42,
            },
            release: None,
            release_etag: None,
            commit: None,
            commit_etag: None,
            root_files: vec![],
            candidates: vec![],
            recommended: None,
            effective_mode: TrackingMode::Release,
            latest_version: Some("v1.0.0".to_owned()),
            existing_pkg: None,
            official_match: None,
            aur_match: None,
            update_available: false,
        }
    }

    #[test]
    fn omnibar_transitions_between_filter_inspect_and_dismiss() {
        let mut bar = OmniBarMode::default();
        assert!(!bar.is_popover_open());

        bar.on_query_changed("ripgrep".to_owned());
        assert!(matches!(bar, OmniBarMode::Filter { .. }));
        assert_eq!(bar.filter_query(), "ripgrep");

        bar.on_query_changed("https://github.com/BurntSushi/ripgrep".to_owned());
        assert!(matches!(bar, OmniBarMode::InspectReady { .. }));
        assert!(bar.is_popover_open());
        assert_eq!(bar.filter_query(), "");

        bar.finish_inspection(sample_inspection("BurntSushi/ripgrep"));
        assert!(matches!(bar, OmniBarMode::InspectResult { .. }));

        bar.dismiss();
        assert!(matches!(bar, OmniBarMode::Filter { ref query } if query.is_empty()));
        assert!(!bar.is_popover_open());
    }

    #[test]
    fn sidebar_filter_matches_pills_and_query() {
        let rel_upd = sample_pkg("sharkdp/bat", TrackingMode::Release, true);
        let git_clean = sample_pkg("zed-industries/zed", TrackingMode::GitCommit, false);

        assert!(SidebarFilter::All.matches(&rel_upd, false, ""));
        assert!(SidebarFilter::Updates.matches(&rel_upd, false, ""));
        assert!(!SidebarFilter::Updates.matches(&git_clean, false, ""));
        assert!(SidebarFilter::Releases.matches(&rel_upd, false, ""));
        assert!(SidebarFilter::Git.matches(&git_clean, false, ""));
        assert!(SidebarFilter::Custom.matches(&git_clean, true, ""));
        assert!(!SidebarFilter::Custom.matches(&git_clean, false, ""));
        assert!(SidebarFilter::All.matches(&rel_upd, false, "SHARKDP"));
        assert!(!SidebarFilter::All.matches(&rel_upd, false, "nonexistent"));
    }

    #[test]
    fn build_console_enforces_cancel_safety_and_log_cap() {
        let mut console = BuildConsoleState::default();
        assert!(console.can_close_window_immediately());
        assert!(!console.can_cancel());

        let repo: RepoId = "sharkdp/bat".parse().expect("valid repo");
        console.start_job(repo.clone(), vec![]);
        assert!(console.is_open);
        assert!(console.is_busy());
        assert!(!console.can_close_window_immediately());
        assert!(console.can_cancel());

        console.apply_event(BuildEvent::PhaseChanged(BuildPhase::InstallingDeps {
            deps: vec!["git".to_owned()],
        }));
        assert!(!console.can_cancel());

        console.apply_event(BuildEvent::PhaseChanged(BuildPhase::Building));
        assert!(console.can_cancel());

        console.apply_event(BuildEvent::PhaseChanged(BuildPhase::InstallingPackage {
            artifacts: vec![],
        }));
        assert!(!console.can_cancel());

        for i in 0..(MAX_CONSOLE_LOG_LINES + 50) {
            console.push_log(format!("line {i}"));
        }
        assert_eq!(console.log_lines.len(), MAX_CONSOLE_LOG_LINES);

        console.finish_job(repo, true, "done".to_owned());
        assert!(!console.is_busy());
        assert!(console.can_close_window_immediately());
    }

    #[test]
    fn rail_section_defaults_to_packages_and_tracks_variants() {
        assert_eq!(RailSection::default(), RailSection::Packages);
        assert_ne!(RailSection::Discover, RailSection::Packages);
        assert_ne!(RailSection::Queue, RailSection::Logs);
    }
}
