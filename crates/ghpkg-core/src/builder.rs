//! Phased unprivileged `makepkg` build runner with safe process-group cancellation.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use crate::domain::{ChecksumTrust, RepoId, TrackedPackage};
use crate::error::CoreError;
use crate::pacman;
use crate::paths::AppPaths;

const SCOPED_HELPER_PATH: &str = "/usr/lib/ghpkg/ghpkg-pacman-helper";

/// Explicit phased state machine for a single **Build Job**.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BuildPhase {
    /// Waiting behind an active build in the serial queue.
    Queued,
    /// Running `makepkg --printsrcinfo` and checking missing dependencies.
    ResolvingDeps,
    /// Paused before privilege escalation to disclose deps, conflicts, and checksum status.
    AwaitingConfirmation {
        /// Unsatisfied `depends`/`makedepends`/`checkdepends`.
        missing_deps: Vec<String>,
        /// Declared `conflicts` from `.SRCINFO`.
        conflicts: Vec<String>,
        /// True when upstream checksum verification is skipped (`SKIP`).
        checksum_unverified: bool,
    },
    /// Installing missing dependencies via privileged `pacman -S --asdeps`.
    InstallingDeps {
        /// Dependencies being installed.
        deps: Vec<String>,
    },
    /// Running unprivileged `makepkg -fC`.
    Building,
    /// Installing built package archive(s) via privileged `pacman -U`.
    InstallingPackage {
        /// Built `.pkg.tar.*` paths being installed.
        artifacts: Vec<PathBuf>,
    },
    /// Syncing live `pacman -Q` state back into `registry.json`.
    SyncingState,
    /// Completed successfully.
    Succeeded,
    /// Terminated with an error.
    Failed {
        /// Human-readable reason for failure.
        reason: String,
    },
    /// Cancelled safely during an unprivileged phase.
    Cancelled,
}

impl BuildPhase {
    /// Returns `true` only when cancellation is safe (never during active `pacman` transactions).
    pub fn is_cancellable(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::ResolvingDeps | Self::AwaitingConfirmation { .. } | Self::Building
        )
    }
}

/// Progress event emitted during a phased **Build Job**.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BuildEvent {
    /// Transitioned into a new [`BuildPhase`].
    PhaseChanged(BuildPhase),
    /// Emitted one output line from `makepkg`, `pacman`, or runner diagnostics.
    LogLine(String),
}

/// Dependencies and conflicts parsed from `makepkg --printsrcinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SrcinfoDeps {
    /// Runtime `depends`.
    pub depends: Vec<String>,
    /// Build-time `makedepends`.
    pub makedepends: Vec<String>,
    /// Test-time `checkdepends`.
    pub checkdepends: Vec<String>,
    /// Declared `conflicts`.
    pub conflicts: Vec<String>,
}

impl SrcinfoDeps {
    /// Returns deduplicated build + runtime dependencies required before `makepkg -fC`.
    pub fn all_required_deps(&self) -> Vec<String> {
        let mut out = Vec::new();
        for item in self
            .depends
            .iter()
            .chain(self.makedepends.iter())
            .chain(self.checkdepends.iter())
        {
            if !out.iter().any(|existing| existing == item) {
                out.push(item.clone());
            }
        }
        out
    }
}

/// Pre-flight build plan presented for confirmation before escalating privileges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildPlan {
    /// Target tracked repository.
    pub repo_id: RepoId,
    /// Path to the durable `PKGBUILD`.
    pub pkgbuild_path: PathBuf,
    /// Working directory inside `~/.cache/ghpkg/build/<slug>`.
    pub build_dir: PathBuf,
    /// Dependencies missing from the local system.
    pub missing_deps: Vec<String>,
    /// Conflicts declared by the package.
    pub conflicts: Vec<String>,
    /// True when the package uses `SKIP` checksum verification.
    pub checksum_unverified: bool,
    /// True if `/var/lib/pacman/db.lck` currently exists.
    pub db_locked: bool,
}

/// Privilege escalation mechanism chosen at runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrivilegeEscalator {
    /// Installed narrow helper covered by Polkit `auth_admin_keep`.
    ScopedHelper(PathBuf),
    /// Development fallback calling bare `pkexec /usr/bin/pacman`.
    BarePkexec,
}

impl PrivilegeEscalator {
    /// Detects whether the packaged Polkit helper is installed.
    pub fn detect() -> Self {
        let helper = PathBuf::from(SCOPED_HELPER_PATH);
        if helper.is_file() {
            Self::ScopedHelper(helper)
        } else {
            Self::BarePkexec
        }
    }

    fn build_command(&self, paths: &AppPaths, op: &PrivilegedOp<'_>) -> Command {
        let mut cmd = Command::new("pkexec");
        match (self, op) {
            (Self::ScopedHelper(helper), PrivilegedOp::InstallDeps(deps)) => {
                cmd.arg(helper).arg("install-deps").args(*deps);
            }
            (Self::ScopedHelper(helper), PrivilegedOp::InstallPackages(files)) => {
                cmd.arg(helper)
                    .arg("install-pkg")
                    .arg("--allowed-dir")
                    .arg(paths.pkgs_cache_dir())
                    .args(*files);
            }
            (Self::ScopedHelper(helper), PrivilegedOp::RemovePackage(pkg)) => {
                cmd.arg(helper).arg("remove-pkg").arg(pkg);
            }
            (Self::BarePkexec, PrivilegedOp::InstallDeps(deps)) => {
                cmd.args([
                    "/usr/bin/env",
                    "LC_ALL=C",
                    "/usr/bin/pacman",
                    "-S",
                    "--needed",
                    "--asdeps",
                    "--noconfirm",
                    "--",
                ])
                .args(*deps);
            }
            (Self::BarePkexec, PrivilegedOp::InstallPackages(files)) => {
                cmd.args([
                    "/usr/bin/env",
                    "LC_ALL=C",
                    "/usr/bin/pacman",
                    "-U",
                    "--needed",
                    "--noconfirm",
                    "--",
                ])
                .args(*files);
            }
            (Self::BarePkexec, PrivilegedOp::RemovePackage(pkg)) => {
                cmd.args([
                    "/usr/bin/env",
                    "LC_ALL=C",
                    "/usr/bin/pacman",
                    "-Rs",
                    "--noconfirm",
                    "--",
                    pkg,
                ]);
            }
        }
        cmd
    }
}

enum PrivilegedOp<'a> {
    InstallDeps(&'a [String]),
    InstallPackages(&'a [PathBuf]),
    RemovePackage(&'a str),
}

/// Parses dependency and conflict fields from `makepkg --printsrcinfo` output.
pub fn parse_srcinfo_deps(srcinfo: &str) -> SrcinfoDeps {
    let mut deps = SrcinfoDeps::default();
    for line in srcinfo.lines() {
        let trimmed = line.trim();
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let value = val.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "depends" => push_unique(&mut deps.depends, value),
            "makedepends" => push_unique(&mut deps.makedepends, value),
            "checkdepends" => push_unique(&mut deps.checkdepends, value),
            "conflicts" => push_unique(&mut deps.conflicts, value),
            _ => {}
        }
    }
    deps
}

/// Runs phased unprivileged `makepkg` builds and scoped privileged `pacman` transactions.
#[derive(Debug, Clone)]
pub struct BuildRunner {
    paths: AppPaths,
    escalator: PrivilegeEscalator,
}

impl BuildRunner {
    /// Creates a new runner targeting `paths` with automatic helper detection.
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            escalator: PrivilegeEscalator::detect(),
        }
    }

    /// Prepares a [`BuildPlan`] by copying `PKGBUILD`, running `--printsrcinfo`, and checking deps.
    pub async fn prepare_plan(&self, pkg: &TrackedPackage) -> Result<BuildPlan, CoreError> {
        let pb_path = self.paths.pkgbuild_file(&pkg.id);
        if !pb_path.is_file() {
            return Err(CoreError::Io {
                path: pb_path,
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "PKGBUILD not found"),
            });
        }

        let build_dir = self.paths.build_cache_dir().join(pkg.id.slug());
        ensure_cache_dirs(&self.paths, &build_dir)?;
        let target_pb = build_dir.join("PKGBUILD");
        fs::copy(&pb_path, &target_pb).map_err(|source| CoreError::Io {
            path: target_pb,
            source,
        })?;

        let output = Command::new("makepkg")
            .arg("--printsrcinfo")
            .current_dir(&build_dir)
            .env("LC_ALL", "C")
            .output()
            .await
            .map_err(|err| CoreError::CommandFailed {
                program: "makepkg".to_owned(),
                message: err.to_string(),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::CommandFailed {
                program: "makepkg --printsrcinfo".to_owned(),
                message: stderr.trim().to_owned(),
            });
        }

        let srcinfo = String::from_utf8_lossy(&output.stdout);
        let parsed = parse_srcinfo_deps(&srcinfo);
        let missing_deps = pacman::check_missing_deps(&parsed.all_required_deps()).await?;

        Ok(BuildPlan {
            repo_id: pkg.id.clone(),
            pkgbuild_path: pb_path,
            build_dir,
            missing_deps,
            conflicts: parsed.conflicts,
            checksum_unverified: matches!(pkg.checksum, ChecksumTrust::Unverified),
            db_locked: pacman::is_db_locked(),
        })
    }

    /// Runs missing-dep install and unprivileged `makepkg -fC`, returning built `.pkg.tar.*` paths.
    pub async fn build_only(
        &self,
        plan: &BuildPlan,
        event_tx: &mpsc::Sender<BuildEvent>,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> Result<Vec<PathBuf>, CoreError> {
        ensure_cache_dirs(&self.paths, &plan.build_dir)?;
        let log_path = self.paths.last_build_log_file(&plan.repo_id);
        let mut log_file = File::create(&log_path).ok();

        if !plan.missing_deps.is_empty() {
            wait_for_db_unlock(event_tx).await;
            emit(
                event_tx,
                BuildEvent::PhaseChanged(BuildPhase::InstallingDeps {
                    deps: plan.missing_deps.clone(),
                }),
            )
            .await;
            self.run_privileged(
                PrivilegedOp::InstallDeps(&plan.missing_deps),
                event_tx,
                &mut log_file,
            )
            .await?;
        }

        emit(event_tx, BuildEvent::PhaseChanged(BuildPhase::Building)).await;
        let cancelled = self
            .run_makepkg_build(&plan.build_dir, event_tx, &mut log_file, cancel_rx)
            .await?;
        if cancelled {
            emit(event_tx, BuildEvent::PhaseChanged(BuildPhase::Cancelled)).await;
            return Err(CoreError::CommandFailed {
                program: "makepkg".to_owned(),
                message: "build cancelled by user".to_owned(),
            });
        }

        self.list_built_packages(&plan.build_dir).await
    }

    /// Installs one or more built `.pkg.tar.*` archives in a single privileged `pacman -U` call.
    pub async fn install_artifacts(
        &self,
        artifacts: &[PathBuf],
        event_tx: &mpsc::Sender<BuildEvent>,
    ) -> Result<(), CoreError> {
        if artifacts.is_empty() {
            return Ok(());
        }
        wait_for_db_unlock(event_tx).await;
        emit(
            event_tx,
            BuildEvent::PhaseChanged(BuildPhase::InstallingPackage {
                artifacts: artifacts.to_vec(),
            }),
        )
        .await;
        let mut no_log = None;
        self.run_privileged(
            PrivilegedOp::InstallPackages(artifacts),
            event_tx,
            &mut no_log,
        )
        .await
    }

    /// Uninstalls an Arch package via privileged `pacman -Rs` without streaming events.
    pub async fn uninstall_package(&self, pkgname: &str) -> Result<(), CoreError> {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        self.uninstall_package_with_events(pkgname, &tx).await
    }

    /// Uninstalls an Arch package via privileged `pacman -Rs`, streaming progress events.
    pub async fn uninstall_package_with_events(
        &self,
        pkgname: &str,
        event_tx: &mpsc::Sender<BuildEvent>,
    ) -> Result<(), CoreError> {
        wait_for_db_unlock(event_tx).await;
        let mut no_log = None;
        self.run_privileged(PrivilegedOp::RemovePackage(pkgname), event_tx, &mut no_log)
            .await
    }

    async fn run_makepkg_build(
        &self,
        build_dir: &Path,
        event_tx: &mpsc::Sender<BuildEvent>,
        log_file: &mut Option<File>,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> Result<bool, CoreError> {
        let mut cmd = Command::new("makepkg");
        cmd.args(["-fC"])
            .current_dir(build_dir)
            .env("PKGDEST", self.paths.pkgs_cache_dir())
            .env("SRCDEST", self.paths.sources_cache_dir())
            .env("BUILDDIR", self.paths.build_cache_dir())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);

        let mut child = cmd.spawn().map_err(|err| CoreError::CommandFailed {
            program: "makepkg".to_owned(),
            message: err.to_string(),
        })?;
        let pgid = child.id();

        let (line_tx, mut line_rx) = mpsc::channel::<String>(128);
        if let Some(stdout) = child.stdout.take() {
            spawn_pipe_reader(stdout, line_tx.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_pipe_reader(stderr, line_tx.clone());
        }
        drop(line_tx);

        let mut cancelled = false;
        loop {
            tokio::select! {
                line = line_rx.recv() => {
                    if let Some(text) = line {
                        write_log_line(log_file, &text);
                        emit(event_tx, BuildEvent::LogLine(text)).await;
                    } else {
                        break;
                    }
                }
                changed = cancel_rx.changed(), if !cancelled => {
                    if changed.is_ok() && *cancel_rx.borrow() {
                        cancelled = true;
                        if let Some(pid) = pgid {
                            terminate_process_group(pid).await;
                        }
                    }
                }
            }
        }

        let status = child.wait().await.map_err(|err| CoreError::CommandFailed {
            program: "makepkg".to_owned(),
            message: err.to_string(),
        })?;
        if cancelled {
            return Ok(true);
        }
        if !status.success() {
            return Err(CoreError::CommandFailed {
                program: "makepkg".to_owned(),
                message: format!("exited with status {status}"),
            });
        }
        Ok(false)
    }

    async fn run_privileged(
        &self,
        op: PrivilegedOp<'_>,
        event_tx: &mpsc::Sender<BuildEvent>,
        log_file: &mut Option<File>,
    ) -> Result<(), CoreError> {
        let mut cmd = self.escalator.build_command(&self.paths, &op);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|err| CoreError::CommandFailed {
            program: "pkexec".to_owned(),
            message: err.to_string(),
        })?;
        let (line_tx, mut line_rx) = mpsc::channel::<String>(64);
        if let Some(stdout) = child.stdout.take() {
            spawn_pipe_reader(stdout, line_tx.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_pipe_reader(stderr, line_tx.clone());
        }
        drop(line_tx);

        while let Some(text) = line_rx.recv().await {
            write_log_line(log_file, &text);
            emit(event_tx, BuildEvent::LogLine(text)).await;
        }

        let status = child.wait().await.map_err(|err| CoreError::CommandFailed {
            program: "pkexec".to_owned(),
            message: err.to_string(),
        })?;
        if !status.success() {
            return Err(CoreError::CommandFailed {
                program: "pkexec".to_owned(),
                message: format!("privileged transaction exited with status {status}"),
            });
        }
        Ok(())
    }

    async fn list_built_packages(&self, build_dir: &Path) -> Result<Vec<PathBuf>, CoreError> {
        let output = Command::new("makepkg")
            .arg("--packagelist")
            .current_dir(build_dir)
            .env("PKGDEST", self.paths.pkgs_cache_dir())
            .env("SRCDEST", self.paths.sources_cache_dir())
            .env("BUILDDIR", self.paths.build_cache_dir())
            .env("LC_ALL", "C")
            .output()
            .await
            .map_err(|err| CoreError::CommandFailed {
                program: "makepkg --packagelist".to_owned(),
                message: err.to_string(),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::CommandFailed {
                program: "makepkg --packagelist".to_owned(),
                message: stderr.trim().to_owned(),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let paths: Vec<PathBuf> = stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .collect();
        if paths.is_empty() {
            return Err(CoreError::CommandFailed {
                program: "makepkg --packagelist".to_owned(),
                message: "no built package archive found in PKGDEST".to_owned(),
            });
        }
        Ok(paths)
    }
}

fn spawn_pipe_reader<R>(stream: R, tx: mpsc::Sender<String>)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if tx.send(line).await.is_err() {
                break;
            }
        }
    });
}

async fn terminate_process_group(pgid: u32) {
    let target = format!("-{pgid}");
    let _ = Command::new("kill")
        .args(["-TERM", "--", &target])
        .status()
        .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let _ = Command::new("kill")
        .args(["-KILL", "--", &target])
        .status()
        .await;
}

async fn wait_for_db_unlock(event_tx: &mpsc::Sender<BuildEvent>) {
    let mut announced = false;
    while pacman::is_db_locked() {
        if !announced {
            emit(
                event_tx,
                BuildEvent::LogLine("Waiting for another pacman process (db.lck)...".to_owned()),
            )
            .await;
            announced = true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn ensure_cache_dirs(paths: &AppPaths, build_dir: &Path) -> Result<(), CoreError> {
    for dir in [
        paths.build_cache_dir(),
        paths.sources_cache_dir(),
        paths.pkgs_cache_dir(),
        build_dir.to_path_buf(),
    ] {
        fs::create_dir_all(&dir).map_err(|source| CoreError::Io { path: dir, source })?;
    }
    Ok(())
}

async fn emit(tx: &mpsc::Sender<BuildEvent>, event: BuildEvent) {
    let _ = tx.send(event).await;
}

fn write_log_line(log_file: &mut Option<File>, line: &str) {
    if let Some(file) = log_file.as_mut() {
        let _ = writeln!(file, "{line}");
    }
}

fn push_unique(target: &mut Vec<String>, item: &str) {
    if !target.iter().any(|existing| existing == item) {
        target.push(item.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn emit_with_dropped_receiver_never_blocks() {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        for i in 0..50 {
            emit(&tx, BuildEvent::LogLine(format!("line {i}"))).await;
        }
    }
}
