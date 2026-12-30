//! Phased build, update, edit, and uninstall CLI command handlers.

use std::io::{self, Write};
use std::process::Command;

use anyhow::{Context, Result, bail};
use ghpkg_core::builder::{BuildEvent, BuildPhase, BuildRunner};
use ghpkg_core::terminal::detect_editor;
use ghpkg_core::{
    AppConfig, AppPaths, GhpkgService, InspectRequest, RegenerateOutcome, RepoId, TrackRequest,
};
use tokio::sync::{mpsc, watch};

use crate::commands::AddArgs;

pub(crate) async fn run_install(
    service: &GhpkgService,
    args: AddArgs,
    auto_confirm: bool,
) -> Result<()> {
    let repo_id: RepoId = args
        .url
        .parse()
        .context("invalid github url or owner/repo")?;
    let entry = service
        .add_or_update(&TrackRequest {
            inspect: InspectRequest {
                repo_id,
                mode: args.mode,
                include_prereleases: args.prerelease,
                asset_pattern: args.asset_pattern,
            },
            candidate_id: args.format,
            force_pkgbuild: false,
        })
        .await
        .context("failed to track repository")?;
    execute_single_build(service, &entry.id, auto_confirm).await
}

pub(crate) async fn run_update(
    service: &GhpkgService,
    raw_id: &str,
    force: bool,
    auto_confirm: bool,
) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let _ = service.check_updates(Some(&repo_id)).await?;
    if let RegenerateOutcome::CustomConflict { path, unified_diff } =
        service.regenerate(&repo_id, force).await?
    {
        println!(
            "Custom PKGBUILD detected at {}:\n{unified_diff}",
            path.display()
        );
        if !auto_confirm && !confirm_prompt("Continue building your custom PKGBUILD? [y/N] ")? {
            return Ok(());
        }
    }
    execute_single_build(service, &repo_id, auto_confirm).await
}

pub(crate) async fn run_update_all(service: &GhpkgService, auto_confirm: bool) -> Result<()> {
    let report = service.check_updates(None).await?;
    let pending: Vec<_> = report
        .packages
        .into_iter()
        .filter(|pkg| pkg.update_available)
        .collect();
    if pending.is_empty() {
        println!("All tracked GitHub packages are already up to date.");
        return Ok(());
    }

    let runner = BuildRunner::new(service.paths().clone());
    let mut built_artifacts = Vec::new();
    let (tx, mut rx) = mpsc::channel(128);
    let log_task = tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            print_build_event(&ev);
        }
    });

    for pkg in &pending {
        println!(
            "==> Preparing {} ({})",
            pkg.id,
            pkg.latest_version.as_deref().unwrap_or("latest")
        );
        let plan = runner.prepare_plan(pkg).await?;
        if !auto_confirm {
            display_plan(&plan);
            if !confirm_prompt("Proceed with build? [y/N] ")? {
                continue;
            }
        }
        let (_cancel_tx, mut cancel_rx) = watch::channel(false);
        let artifacts = runner.build_only(&plan, &tx, &mut cancel_rx).await?;
        built_artifacts.extend(artifacts);
    }

    if !built_artifacts.is_empty() {
        runner.install_artifacts(&built_artifacts, &tx).await?;
    }
    drop(tx);
    let _ = log_task.await;
    let _ = service.check_updates(None).await;
    println!("Updated {} package(s).", pending.len());
    Ok(())
}

pub(crate) fn run_edit(paths: &AppPaths, config: &AppConfig, raw_id: &str) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let pb = paths.pkgbuild_file(&repo_id);
    if !pb.is_file() {
        bail!("PKGBUILD not found for {repo_id} at {}", pb.display());
    }
    let editor = detect_editor(config.editor.as_deref());
    let status = Command::new(&editor)
        .arg(&pb)
        .status()
        .with_context(|| format!("failed to launch editor `{editor}`"))?;
    if !status.success() {
        bail!("editor `{editor}` exited with status {status}");
    }
    Ok(())
}

async fn execute_single_build(
    service: &GhpkgService,
    repo_id: &RepoId,
    auto_confirm: bool,
) -> Result<()> {
    let entry = service
        .store()
        .load()?
        .find(repo_id)
        .cloned()
        .with_context(|| format!("package {repo_id} is not tracked"))?;

    let runner = BuildRunner::new(service.paths().clone());
    let plan = runner.prepare_plan(&entry).await?;
    display_plan(&plan);

    if !auto_confirm && !confirm_prompt("Proceed with build & install? [y/N] ")? {
        println!("Cancelled.");
        return Ok(());
    }

    let (tx, mut rx) = mpsc::channel(128);
    let log_task = tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            print_build_event(&ev);
        }
    });
    let (_cancel_tx, mut cancel_rx) = watch::channel(false);
    let artifacts = runner.build_only(&plan, &tx, &mut cancel_rx).await?;
    runner.install_artifacts(&artifacts, &tx).await?;
    drop(tx);
    let _ = log_task.await;

    let _ = service.check_updates(Some(repo_id)).await;
    println!("Successfully installed {repo_id}.");
    Ok(())
}

fn display_plan(plan: &ghpkg_core::BuildPlan) {
    println!("PKGBUILD: {}", plan.pkgbuild_path.display());
    if plan.checksum_unverified {
        println!("WARNING: Upstream provides no checksum file (sha256sums=('SKIP')).");
    }
    if !plan.conflicts.is_empty() {
        println!("Conflicts: {}", plan.conflicts.join(", "));
    }
    if !plan.missing_deps.is_empty() {
        println!("Missing dependencies: {}", plan.missing_deps.join(", "));
    }
    if plan.db_locked {
        println!("Note: /var/lib/pacman/db.lck is present; build will wait before installing.");
    }
}

fn confirm_prompt(prompt: &str) -> Result<bool> {
    print!("{prompt}");
    io::stdout().flush().context("flush stdout")?;
    let mut input = String::new();
    io::stdin().read_line(&mut input).context("read stdin")?;
    let ans = input.trim().to_ascii_lowercase();
    Ok(ans == "y" || ans == "yes")
}

fn print_build_event(event: &BuildEvent) {
    match event {
        BuildEvent::PhaseChanged(phase) => match phase {
            BuildPhase::InstallingDeps { deps } => {
                println!("==> Installing missing deps: {}", deps.join(", "));
            }
            BuildPhase::Building => println!("==> Building package (makepkg -fC)..."),
            BuildPhase::InstallingPackage { artifacts } => {
                println!("==> Installing {} package archive(s)...", artifacts.len());
            }
            BuildPhase::Cancelled => println!("==> Build cancelled."),
            _ => {}
        },
        BuildEvent::LogLine(line) => println!("{line}"),
        _ => {}
    }
}
