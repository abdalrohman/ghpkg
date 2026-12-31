//! High-level async orchestration combining GitHub API, detection, `PKGBUILD` generation,
//! `pacman` state queries, and locked registry persistence.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::config::AppConfig;
use crate::detector::{
    DetectionInput, InstallCandidate, SourceKind, detect_candidates, is_checksum_asset,
    parse_checksums,
};
use crate::domain::{PackageOverrides, RepoId, TrackedPackage, TrackingMode};
use crate::error::CoreError;
use crate::github::{
    CommitInfo, FetchOutcome, GitHubClient, RateLimitStatus, ReleaseInfo, RepoInfo,
};
use crate::metadata::{
    ExtractedMetadata, extract_cargo_sys_hints, extract_cmake_hints, extract_meson_metadata,
    extract_package_json_bins, extract_pyproject_metadata,
};
use crate::pacman::{self, AurPackageInfo, ExistingPacmanPkg, OfficialRepoMatch};
use crate::paths::AppPaths;
use crate::pkgbuild::{
    PkgbuildInput, PkgbuildSyncState, detect_pkgbuild_state, generate_pkgbuild,
    replace_custom_pkgbuild_with_backup, sanitize_base_name, sanitize_pkgname, sanitize_pkgver,
    unified_diff, write_pkgbuild_files,
};
use crate::registry::RegistryStore;
use crate::time::utc_now_rfc3339;

/// Request parameters for inspecting a GitHub repository.
#[derive(Debug, Clone)]
pub struct InspectRequest {
    /// Target GitHub repository identifier.
    pub repo_id: RepoId,
    /// Optional explicit tracking mode (`None` = auto).
    pub mode: Option<TrackingMode>,
    /// Whether to include prereleases when querying GitHub releases.
    pub include_prereleases: bool,
    /// Optional saved asset glob pattern for ranking.
    pub asset_pattern: Option<String>,
}

/// Request parameters for registering or updating a **Tracked Package**.
#[derive(Debug, Clone)]
pub struct TrackRequest {
    /// Target repository inspection parameters.
    pub inspect: InspectRequest,
    /// Optional explicit candidate ID or format slug to select.
    pub candidate_id: Option<String>,
    /// Overwrite an existing `Custom PKGBUILD` (creating `PKGBUILD.bak`).
    pub force_pkgbuild: bool,
}

/// Full result returned by [`GhpkgService::inspect`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoInspection {
    /// Repository metadata.
    pub repo_info: RepoInfo,
    /// Latest matching release, if any.
    pub release: Option<ReleaseInfo>,
    /// Release API `ETag`.
    pub release_etag: Option<String>,
    /// Latest branch commit, if any.
    pub commit: Option<CommitInfo>,
    /// Commit API `ETag`.
    pub commit_etag: Option<String>,
    /// Root filenames in the repository.
    pub root_files: Vec<String>,
    /// Ranked install candidates.
    pub candidates: Vec<InstallCandidate>,
    /// Recommended (highest-ranked) candidate.
    pub recommended: Option<InstallCandidate>,
    /// Effective tracking mode.
    pub effective_mode: TrackingMode,
    /// Latest version label (tag or short commit SHA).
    pub latest_version: Option<String>,
    /// Existing local Arch package match, if installed.
    pub existing_pkg: Option<ExistingPacmanPkg>,
    /// Official Arch Linux sync repo match, if present.
    pub official_match: Option<OfficialRepoMatch>,
    /// Optional AUR package match, if present.
    pub aur_match: Option<AurPackageInfo>,
    /// Whether an update is available over the installed version.
    pub update_available: bool,
}

/// Outcome of regenerating a tracked package's `PKGBUILD`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RegenerateOutcome {
    /// `PKGBUILD` was written cleanly.
    Regenerated {
        /// Path to the updated `PKGBUILD`.
        path: PathBuf,
        /// SHA-256 of the newly generated file.
        sha256: String,
    },
    /// Existing `PKGBUILD` was modified externally; diff returned without overwriting.
    CustomConflict {
        /// Path to the protected `PKGBUILD`.
        path: PathBuf,
        /// Unified diff comparing current custom edits against proposed generation.
        unified_diff: String,
    },
}

/// Per-repository error captured during a batch update check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckError {
    /// Repository that failed to check.
    pub id: RepoId,
    /// Human-readable error message.
    pub message: String,
}

/// Result of running [`GhpkgService::check_updates`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckReport {
    /// RFC 3339 UTC timestamp of the check pass.
    pub checked_at: String,
    /// Total tracked packages.
    pub total: usize,
    /// Number of packages with updates ready.
    pub update_count: usize,
    /// Per-package non-fatal errors encountered during checking.
    pub errors: Vec<UpdateCheckError>,
    /// Latest GitHub API rate-limit telemetry, if observed.
    pub rate_limit: Option<RateLimitStatus>,
    /// Updated tracked package snapshots.
    pub packages: Vec<TrackedPackage>,
}

/// High-level service orchestrating `ghpkg-core` operations.
#[derive(Debug, Clone)]
pub struct GhpkgService {
    paths: AppPaths,
    config: AppConfig,
    store: RegistryStore,
    github: GitHubClient,
}

impl GhpkgService {
    /// Constructs a new service instance from resolved dependencies.
    pub fn new(paths: AppPaths, config: AppConfig, github: GitHubClient) -> Self {
        let store = RegistryStore::new(paths.clone());
        Self {
            paths,
            config,
            store,
            github,
        }
    }

    /// Returns a reference to the backing [`RegistryStore`].
    pub fn store(&self) -> &RegistryStore {
        &self.store
    }

    /// Returns a reference to the active [`AppPaths`].
    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    /// Inspects a GitHub repository, ranks **Install Candidates**, and checks local/AUR collisions.
    pub async fn inspect(&self, req: &InspectRequest) -> Result<RepoInspection, CoreError> {
        let repo_info = self.github.get_repo(&req.repo_id).await?;
        let base_name = sanitize_base_name(repo_info.id.repo());
        let (release, release_etag) = self
            .fetch_release_state(&req.repo_id, req.include_prereleases)
            .await?;
        let (commit, commit_etag) = self
            .fetch_commit_state(&req.repo_id, &repo_info.default_branch)
            .await;

        let root_ref = if req.mode == Some(TrackingMode::GitCommit) {
            commit.as_ref().map(|c| c.sha.as_str())
        } else {
            release
                .as_ref()
                .map(|r| r.tag_name.as_str())
                .or_else(|| commit.as_ref().map(|c| c.sha.as_str()))
        };
        let root_files = self.github.get_root_contents(&req.repo_id, root_ref).await;
        let checksums = match &release {
            Some(rel) => self.fetch_checksums(&rel.assets).await,
            None => BTreeMap::new(),
        };

        let candidates = detect_candidates(&DetectionInput {
            repo_info: &repo_info,
            release: release.as_ref(),
            commit: commit.as_ref(),
            root_files: &root_files,
            checksums: &checksums,
            mode: req.mode,
            asset_pattern: req.asset_pattern.as_deref(),
        });
        let recommended = candidates.first().cloned();
        let effective_mode = resolve_effective_mode(req.mode, recommended.as_ref());
        let (existing_pkg, official_match, aur_match) =
            self.query_local_collisions(&req.repo_id, &base_name).await;
        let latest_version =
            resolve_latest_version(effective_mode, release.as_ref(), commit.as_ref());
        let update_available = compute_update_flag(
            effective_mode,
            existing_pkg.as_ref().map(|p| p.version.as_str()),
            None,
            release.as_ref().map(|r| r.tag_name.as_str()),
            commit.as_ref().map(|c| c.sha.as_str()),
        )
        .await;

        Ok(RepoInspection {
            repo_info,
            release,
            release_etag,
            commit,
            commit_etag,
            root_files,
            candidates,
            recommended,
            effective_mode,
            latest_version,
            existing_pkg,
            official_match,
            aur_match,
            update_available,
        })
    }

    /// Registers or updates a **Tracked Package** and generates its `PKGBUILD`.
    pub async fn add_or_update(&self, req: &TrackRequest) -> Result<TrackedPackage, CoreError> {
        let inspection = self.inspect(&req.inspect).await?;
        let candidate = select_candidate(&inspection.candidates, req.candidate_id.as_deref())
            .ok_or_else(|| CoreError::NoCandidates {
                repo: req.inspect.repo_id.to_string(),
            })?
            .clone();
        let mode = if candidate.source_kind == SourceKind::Git {
            TrackingMode::GitCommit
        } else {
            TrackingMode::Release
        };

        let prev = self.store.load()?.find(&req.inspect.repo_id).cloned();
        let overrides = prev
            .as_ref()
            .map_or_else(PackageOverrides::default, |p| p.overrides.clone());
        let base_name = sanitize_base_name(inspection.repo_info.id.repo());
        let pkgbuild_text = self
            .render_pkgbuild_for_inspection(&inspection, &candidate, mode, &base_name, &overrides)
            .await;

        let recorded_sha = self.persist_pkgbuild_respecting_custom(
            &req.inspect.repo_id,
            &pkgbuild_text,
            prev.as_ref()
                .and_then(|p| p.generated_pkgbuild_sha256.as_deref()),
            req.force_pkgbuild,
        )?;
        let entry = build_tracked_entry(
            req,
            TrackBuildContext {
                inspection,
                candidate,
                mode,
                base_name,
                recorded_sha,
                prev,
                overrides,
            },
        )
        .await;

        let saved = entry.clone();
        self.store.mutate(|reg| reg.upsert(entry))?;
        Ok(saved)
    }

    async fn fetch_release_state(
        &self,
        id: &RepoId,
        include_prereleases: bool,
    ) -> Result<(Option<ReleaseInfo>, Option<String>), CoreError> {
        match self
            .github
            .get_latest_release(id, None, include_prereleases)
            .await?
        {
            Some(FetchOutcome::Fresh { value, etag }) => Ok((Some(value), etag)),
            _ => Ok((None, None)),
        }
    }

    async fn fetch_commit_state(
        &self,
        id: &RepoId,
        branch: &str,
    ) -> (Option<CommitInfo>, Option<String>) {
        match self.github.get_latest_commit(id, branch, None).await {
            Ok(FetchOutcome::Fresh { value, etag }) => (Some(value), etag),
            _ => (None, None),
        }
    }

    async fn query_local_collisions(
        &self,
        repo_id: &RepoId,
        base_name: &str,
    ) -> (
        Option<ExistingPacmanPkg>,
        Option<OfficialRepoMatch>,
        Option<AurPackageInfo>,
    ) {
        let existing_pkg = pacman::find_existing_package(repo_id, base_name).await;
        let official_match = pacman::query_sync_package(base_name).await;
        let aur_match = if self.config.aur_collision_check {
            self.github.query_aur_info(base_name).await
        } else {
            None
        };
        (existing_pkg, official_match, aur_match)
    }

    async fn render_pkgbuild_for_inspection(
        &self,
        inspection: &RepoInspection,
        candidate: &InstallCandidate,
        mode: TrackingMode,
        base_name: &str,
        overrides: &PackageOverrides,
    ) -> String {
        let git_ref = if mode == TrackingMode::GitCommit {
            inspection.commit.as_ref().map(|c| c.sha.as_str())
        } else {
            inspection.release.as_ref().map(|r| r.tag_name.as_str())
        };
        let extracted = self
            .extract_repo_metadata(
                &inspection.repo_info.id,
                git_ref,
                &inspection.root_files,
                base_name,
            )
            .await;
        let version_str = inspection
            .release
            .as_ref()
            .map_or("0.1.0", |r| r.tag_name.as_str());
        generate_pkgbuild(&PkgbuildInput {
            repo_info: &inspection.repo_info,
            candidate,
            mode,
            version_str,
            commit_sha: inspection.commit.as_ref().map(|c| c.sha.as_str()),
            existing_pkg: inspection.existing_pkg.as_ref(),
            root_files: &inspection.root_files,
            extracted: &extracted,
            overrides,
        })
    }

    fn persist_pkgbuild_respecting_custom(
        &self,
        id: &RepoId,
        pkgbuild_text: &str,
        prev_sha: Option<&str>,
        force: bool,
    ) -> Result<Option<String>, CoreError> {
        let sync_state = detect_pkgbuild_state(&self.paths.pkgbuild_file(id), prev_sha);
        if force || !matches!(sync_state, PkgbuildSyncState::CustomModified) {
            let sha = if matches!(sync_state, PkgbuildSyncState::CustomModified) {
                replace_custom_pkgbuild_with_backup(&self.paths, id, pkgbuild_text)?
            } else {
                write_pkgbuild_files(&self.paths, id, pkgbuild_text)?
            };
            Ok(Some(sha))
        } else {
            Ok(prev_sha.map(str::to_owned))
        }
    }

    /// Regenerates a tracked package's `PKGBUILD`, protecting custom edits unless `force` is set.
    pub async fn regenerate(
        &self,
        id: &RepoId,
        force: bool,
    ) -> Result<RegenerateOutcome, CoreError> {
        let entry = self
            .store
            .load()?
            .find(id)
            .cloned()
            .ok_or_else(|| CoreError::NotTracked {
                repo: id.to_string(),
            })?;

        let live_path = self.paths.pkgbuild_file(id);
        let sync_state =
            detect_pkgbuild_state(&live_path, entry.generated_pkgbuild_sha256.as_deref());
        let inspection = self
            .inspect(&InspectRequest {
                repo_id: id.clone(),
                mode: Some(entry.mode),
                include_prereleases: entry.include_prereleases,
                asset_pattern: entry.asset_pattern.clone(),
            })
            .await?;
        let candidate = select_candidate(&inspection.candidates, Some(&entry.candidate_id))
            .ok_or_else(|| CoreError::NoCandidates {
                repo: id.to_string(),
            })?;

        let base_name = sanitize_base_name(id.repo());
        let git_ref = inspection.release.as_ref().map(|r| r.tag_name.as_str());
        let extracted = self
            .extract_repo_metadata(id, git_ref, &inspection.root_files, &base_name)
            .await;
        let version_str = inspection
            .release
            .as_ref()
            .map_or("0.1.0", |r| r.tag_name.as_str());
        let proposed = generate_pkgbuild(&PkgbuildInput {
            repo_info: &inspection.repo_info,
            candidate,
            mode: entry.mode,
            version_str,
            commit_sha: inspection.commit.as_ref().map(|c| c.sha.as_str()),
            existing_pkg: inspection.existing_pkg.as_ref(),
            root_files: &inspection.root_files,
            extracted: &extracted,
            overrides: &entry.overrides,
        });

        if matches!(sync_state, PkgbuildSyncState::CustomModified) && !force {
            let current = fs::read_to_string(&live_path).unwrap_or_default();
            return Ok(RegenerateOutcome::CustomConflict {
                path: live_path,
                unified_diff: unified_diff(&current, &proposed),
            });
        }

        let sha256 = if matches!(sync_state, PkgbuildSyncState::CustomModified) {
            replace_custom_pkgbuild_with_backup(&self.paths, id, &proposed)?
        } else {
            write_pkgbuild_files(&self.paths, id, &proposed)?
        };

        self.store.mutate(|reg| {
            if let Some(pkg) = reg.packages.iter_mut().find(|p| p.id == *id) {
                pkg.generated_pkgbuild_sha256 = Some(sha256.clone());
            }
        })?;

        Ok(RegenerateOutcome::Regenerated {
            path: live_path,
            sha256,
        })
    }

    /// Switches a tracked package's tracking mode and regenerates its `PKGBUILD`.
    pub async fn set_mode(
        &self,
        id: &RepoId,
        mode: TrackingMode,
    ) -> Result<TrackedPackage, CoreError> {
        let entry = self
            .store
            .load()?
            .find(id)
            .cloned()
            .ok_or_else(|| CoreError::NotTracked {
                repo: id.to_string(),
            })?;
        self.add_or_update(&TrackRequest {
            inspect: InspectRequest {
                repo_id: id.clone(),
                mode: Some(mode),
                include_prereleases: entry.include_prereleases,
                asset_pattern: entry.asset_pattern,
            },
            candidate_id: None,
            force_pkgbuild: false,
        })
        .await
    }

    /// Stops tracking a repository and removes its local metadata directory.
    pub fn remove_tracking(&self, id: &RepoId) -> Result<bool, CoreError> {
        let removed = self.store.mutate(|reg| reg.remove(id))?;
        let pkg_dir = self.paths.package_dir(id);
        if pkg_dir.exists() {
            let _ = fs::remove_dir_all(pkg_dir);
        }
        Ok(removed)
    }

    /// Queries live `pacman -Q` state for `ids` and persists installed fields into the registry.
    pub async fn sync_installed_packages(&self, ids: &[RepoId]) -> Result<(), CoreError> {
        if ids.is_empty() {
            return Ok(());
        }
        let entries: Vec<TrackedPackage> = self
            .store
            .load()?
            .packages
            .into_iter()
            .filter(|p| ids.iter().any(|id| id == &p.id))
            .collect();
        let mut updates = BTreeMap::new();
        for mut entry in entries {
            sync_entry_installed_state(&mut entry).await;
            updates.insert(entry.id.as_str().to_ascii_lowercase(), entry);
        }
        self.store.mutate(|reg| {
            for pkg in &mut reg.packages {
                if let Some(fresh) = updates.remove(&pkg.id.as_str().to_ascii_lowercase()) {
                    pkg.installed_pkgname = fresh.installed_pkgname;
                    pkg.installed_version = fresh.installed_version;
                    pkg.installed_commit = fresh.installed_commit;
                    pkg.update_available = fresh.update_available;
                }
            }
        })
    }

    /// Runs a bounded concurrent update check honoring cached `ETag`s.
    pub async fn check_updates(
        &self,
        target: Option<&RepoId>,
    ) -> Result<UpdateCheckReport, CoreError> {
        let registry = self.store.load()?;
        let checked_at = utc_now_rfc3339();
        let concurrency = usize::from(self.config.max_concurrent_checks.max(1));
        let semaphore = Arc::new(Semaphore::new(concurrency));

        let mut handles = Vec::new();
        for entry in registry.packages {
            if let Some(id) = target
                && !entry.id.eq_ignore_ascii_case(id.as_str())
            {
                continue;
            }
            let sem = Arc::clone(&semaphore);
            let client = self.github.clone();
            let now = checked_at.clone();
            handles.push(tokio::spawn(async move {
                let Ok(_permit) = sem.acquire().await else {
                    return (
                        entry.clone(),
                        Some(UpdateCheckError {
                            id: entry.id,
                            message: "update check semaphore closed".to_owned(),
                        }),
                    );
                };
                check_single_entry(client, entry, now).await
            }));
        }

        let mut updated_map = BTreeMap::new();
        let mut errors = Vec::new();
        for handle in handles {
            match handle.await {
                Ok((entry, maybe_err)) => {
                    updated_map.insert(entry.id.as_str().to_ascii_lowercase(), entry);
                    if let Some(err) = maybe_err {
                        errors.push(err);
                    }
                }
                Err(join_err) => {
                    if let Ok(fallback_id) = "unknown/task".parse::<RepoId>() {
                        errors.push(UpdateCheckError {
                            id: fallback_id,
                            message: join_err.to_string(),
                        });
                    }
                }
            }
        }

        let saved_packages = self.store.mutate(|reg| {
            for pkg in &mut reg.packages {
                if let Some(fresh) = updated_map.remove(&pkg.id.as_str().to_ascii_lowercase()) {
                    *pkg = fresh;
                }
            }
            reg.last_check = Some(checked_at.clone());
            reg.packages.clone()
        })?;

        let update_count = saved_packages.iter().filter(|p| p.update_available).count();
        Ok(UpdateCheckReport {
            checked_at,
            total: saved_packages.len(),
            update_count,
            errors,
            rate_limit: self.github.latest_rate_limit(),
            packages: saved_packages,
        })
    }

    async fn fetch_checksums(
        &self,
        assets: &[crate::github::ReleaseAsset],
    ) -> BTreeMap<String, String> {
        let mut texts = Vec::new();
        for asset in assets {
            if is_checksum_asset(&asset.name)
                && let Ok(body) = self.github.fetch_text_url(&asset.download_url).await
            {
                texts.push((asset.name.clone(), body));
            }
        }
        parse_checksums(assets, &texts)
    }

    async fn extract_repo_metadata(
        &self,
        id: &RepoId,
        git_ref: Option<&str>,
        root_files: &[String],
        base_name: &str,
    ) -> ExtractedMetadata {
        let mut merged = ExtractedMetadata::default();
        let Some(r) = git_ref else {
            return merged;
        };

        if root_files.iter().any(|f| f == "meson.build") {
            let build = self.github.fetch_raw_repo_file(id, r, "meson.build").await;
            let opts = if root_files.iter().any(|f| f == "meson_options.txt") {
                self.github
                    .fetch_raw_repo_file(id, r, "meson_options.txt")
                    .await
            } else {
                None
            };
            let m = extract_meson_metadata(build.as_deref(), opts.as_deref());
            merged.meson_flags = m.meson_flags;
            merged.meson_has_build_revision = m.meson_has_build_revision;
            merged.hinted_depends.extend(m.hinted_depends);
        }

        if root_files.iter().any(|f| f == "pyproject.toml")
            && let Some(text) = self
                .github
                .fetch_raw_repo_file(id, r, "pyproject.toml")
                .await
        {
            let m = extract_pyproject_metadata(&text);
            merged.makedepends.extend(m.makedepends);
            merged.hinted_depends.extend(m.hinted_depends);
        }

        if root_files.iter().any(|f| f == "package.json")
            && let Some(text) = self.github.fetch_raw_repo_file(id, r, "package.json").await
        {
            merged.node_bins = extract_package_json_bins(&text, base_name);
        }

        if root_files.iter().any(|f| f == "Cargo.toml")
            && let Some(text) = self.github.fetch_raw_repo_file(id, r, "Cargo.toml").await
        {
            let m = extract_cargo_sys_hints(&text);
            merged.hinted_depends.extend(m.hinted_depends);
        }

        if root_files.iter().any(|f| f == "CMakeLists.txt")
            && let Some(text) = self
                .github
                .fetch_raw_repo_file(id, r, "CMakeLists.txt")
                .await
        {
            let m = extract_cmake_hints(&text);
            merged.hinted_depends.extend(m.hinted_depends);
        }

        merged
    }
}

/// Candidate local Arch package names queried via `pacman -Q` for `entry`.
pub fn installed_lookup_names(entry: &TrackedPackage) -> Vec<String> {
    let base_name = sanitize_base_name(&entry.repo);
    vec![
        entry.pkgname.clone(),
        entry.installed_pkgname.clone().unwrap_or_default(),
        base_name.clone(),
        format!("{base_name}-git"),
        format!("{base_name}-bin"),
    ]
}

async fn sync_entry_installed_state(entry: &mut TrackedPackage) {
    let lookup = installed_lookup_names(entry);
    if let Some((name, ver)) = pacman::query_installed_version(&lookup).await {
        entry.installed_pkgname = Some(name);
        entry.installed_commit =
            extract_git_sha_from_pkgver(&ver).or_else(|| entry.installed_commit.take());
        entry.installed_version = Some(ver);
    } else {
        entry.installed_pkgname = None;
        entry.installed_version = None;
    }
    entry.update_available = compute_update_flag(
        entry.mode,
        entry.installed_version.as_deref(),
        entry.installed_commit.as_deref(),
        entry
            .latest_tag
            .as_deref()
            .or(entry.latest_version.as_deref()),
        entry.latest_commit.as_deref(),
    )
    .await;
}

async fn check_single_entry(
    client: GitHubClient,
    mut entry: TrackedPackage,
    now: String,
) -> (TrackedPackage, Option<UpdateCheckError>) {
    sync_entry_installed_state(&mut entry).await;

    let check_err = match entry.mode {
        TrackingMode::GitCommit => {
            match client
                .get_latest_commit(&entry.id, &entry.branch, entry.commit_etag.as_deref())
                .await
            {
                Ok(FetchOutcome::Fresh { value, etag }) => {
                    entry.commit_etag = etag;
                    entry.latest_version = Some(value.short_sha);
                    entry.latest_commit = Some(value.sha);
                    None
                }
                Ok(FetchOutcome::NotModified) => None,
                Err(err) => Some(UpdateCheckError {
                    id: entry.id.clone(),
                    message: err.to_string(),
                }),
            }
        }
        TrackingMode::Release => {
            match client
                .get_latest_release(
                    &entry.id,
                    entry.release_etag.as_deref(),
                    entry.include_prereleases,
                )
                .await
            {
                Ok(Some(FetchOutcome::Fresh { value, etag })) => {
                    entry.release_etag = etag;
                    entry.latest_version = Some(value.tag_name.clone());
                    entry.latest_tag = Some(value.tag_name);
                    None
                }
                Ok(Some(FetchOutcome::NotModified) | None) => None,
                Err(err) => Some(UpdateCheckError {
                    id: entry.id.clone(),
                    message: err.to_string(),
                }),
            }
        }
    };

    entry.update_available = compute_update_flag(
        entry.mode,
        entry.installed_version.as_deref(),
        entry.installed_commit.as_deref(),
        entry
            .latest_tag
            .as_deref()
            .or(entry.latest_version.as_deref()),
        entry.latest_commit.as_deref(),
    )
    .await;
    entry.last_checked = Some(now);
    (entry, check_err)
}

fn resolve_effective_mode(
    requested: Option<TrackingMode>,
    recommended: Option<&InstallCandidate>,
) -> TrackingMode {
    match requested {
        Some(m) => m,
        None if recommended.is_some_and(|c| c.source_kind == SourceKind::Git) => {
            TrackingMode::GitCommit
        }
        None => TrackingMode::Release,
    }
}

fn resolve_latest_version(
    mode: TrackingMode,
    release: Option<&ReleaseInfo>,
    commit: Option<&CommitInfo>,
) -> Option<String> {
    match mode {
        TrackingMode::Release => release
            .map(|r| r.tag_name.clone())
            .or_else(|| commit.map(|c| c.short_sha.clone())),
        TrackingMode::GitCommit => commit.map(|c| c.short_sha.clone()),
    }
}

struct TrackBuildContext {
    inspection: RepoInspection,
    candidate: InstallCandidate,
    mode: TrackingMode,
    base_name: String,
    recorded_sha: Option<String>,
    prev: Option<TrackedPackage>,
    overrides: PackageOverrides,
}

async fn build_tracked_entry(req: &TrackRequest, ctx: TrackBuildContext) -> TrackedPackage {
    let pkgname = sanitize_pkgname(ctx.inspection.repo_info.id.repo(), ctx.mode);
    let lookup_names = vec![
        pkgname.clone(),
        ctx.inspection
            .existing_pkg
            .as_ref()
            .map_or_default(|p| p.name.clone()),
        ctx.base_name,
    ];
    let live_pkg = pacman::query_installed_version(&lookup_names).await;

    TrackedPackage {
        id: ctx.inspection.repo_info.id.clone(),
        owner: ctx.inspection.repo_info.id.owner().to_owned(),
        repo: ctx.inspection.repo_info.id.repo().to_owned(),
        url: ctx.inspection.repo_info.html_url,
        description: ctx.inspection.repo_info.description,
        license: ctx.inspection.repo_info.license,
        branch: ctx.inspection.repo_info.default_branch,
        pkgname,
        installed_pkgname: live_pkg.as_ref().map(|(n, _)| n.clone()),
        installed_version: live_pkg.as_ref().map(|(_, v)| v.clone()),
        installed_commit: live_pkg
            .as_ref()
            .and_then(|(_, v)| extract_git_sha_from_pkgver(v)),
        mode: ctx.mode,
        include_prereleases: req.inspect.include_prereleases,
        asset_pattern: req.inspect.asset_pattern.clone(),
        format: ctx.candidate.format,
        candidate_id: ctx.candidate.id,
        asset_name: Some(ctx.candidate.asset_name),
        asset_url: ctx.candidate.asset_url,
        checksum: ctx.candidate.checksum,
        latest_version: ctx.inspection.latest_version,
        latest_tag: ctx.inspection.release.map(|r| r.tag_name),
        latest_commit: ctx.inspection.commit.map(|c| c.sha),
        release_etag: ctx.inspection.release_etag,
        commit_etag: ctx.inspection.commit_etag,
        update_available: ctx.inspection.update_available,
        generated_pkgbuild_sha256: ctx.recorded_sha,
        last_notified_version: ctx.prev.and_then(|p| p.last_notified_version),
        last_checked: Some(utc_now_rfc3339()),
        overrides: ctx.overrides,
    }
}

fn select_candidate<'a>(
    candidates: &'a [InstallCandidate],
    requested: Option<&str>,
) -> Option<&'a InstallCandidate> {
    if let Some(id) = requested
        && let Some(found) = candidates.iter().find(|c| c.id == id)
    {
        return Some(found);
    }
    candidates.first()
}

async fn compute_update_flag(
    mode: TrackingMode,
    installed_ver: Option<&str>,
    installed_commit: Option<&str>,
    latest_tag: Option<&str>,
    latest_commit: Option<&str>,
) -> bool {
    let Some(inst) = installed_ver else {
        return false;
    };
    match mode {
        TrackingMode::GitCommit => {
            let Some(latest_sha) = latest_commit.filter(|s| !s.is_empty()) else {
                return false;
            };
            let current_sha = installed_commit
                .map(str::to_owned)
                .or_else(|| extract_git_sha_from_pkgver(inst));
            let Some(cur) = current_sha else {
                return true;
            };
            let cur_low = cur.to_ascii_lowercase();
            let lat_low = latest_sha.to_ascii_lowercase();
            !lat_low.starts_with(&cur_low) && !cur_low.starts_with(&lat_low[..lat_low.len().min(9)])
        }
        TrackingMode::Release => {
            let Some(tag) = latest_tag.filter(|s| !s.is_empty()) else {
                return false;
            };
            let inst_base = strip_pkgrel_and_git_suffix(inst);
            let clean_inst = sanitize_pkgver(inst_base, "0");
            let clean_latest = sanitize_pkgver(tag, "0");
            pacman::compare_versions(&clean_inst, &clean_latest).await == Ordering::Less
        }
    }
}

fn strip_pkgrel_and_git_suffix(ver: &str) -> &str {
    let no_rel = ver.split_once('-').map_or(ver, |(head, _)| head);
    no_rel.split_once(".r").map_or(no_rel, |(head, _)| head)
}

fn extract_git_sha_from_pkgver(ver: &str) -> Option<String> {
    let (_, tail) = ver.rsplit_once(".g")?;
    let sha: String = tail.chars().take_while(char::is_ascii_hexdigit).collect();
    if sha.len() >= 7 { Some(sha) } else { None }
}
