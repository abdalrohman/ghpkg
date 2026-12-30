//! Subcommand handlers for the `ghpkg` CLI.

use anyhow::{Context, Result, bail};
use ghpkg_core::{
    AppPaths, ChecksumTrust, GhpkgService, InspectRequest, RegenerateOutcome, RegistryStore,
    RepoId, TrackRequest, TrackingMode,
};
use ghpkg_desktop::APP_ID;

pub(crate) struct AddArgs {
    pub(crate) url: String,
    pub(crate) mode: Option<TrackingMode>,
    pub(crate) format: Option<String>,
    pub(crate) prerelease: bool,
    pub(crate) asset_pattern: Option<String>,
    pub(crate) json: bool,
}

pub(crate) fn run_paths(paths: &AppPaths) {
    println!("app_id: {APP_ID}");
    println!("config: {}", paths.config_file().display());
    println!("registry: {}", paths.registry_file().display());
    println!("packages: {}", paths.packages_dir().display());
    println!("build_cache: {}", paths.build_cache_dir().display());
    println!("sources_cache: {}", paths.sources_cache_dir().display());
    println!("pkgs_cache: {}", paths.pkgs_cache_dir().display());
}

pub(crate) fn run_list(paths: &AppPaths, as_json: bool) -> Result<()> {
    let store = RegistryStore::new(paths.clone());
    let registry = store.load().context("failed to load package registry")?;

    if as_json {
        print_json(&registry)?;
        return Ok(());
    }
    if registry.packages.is_empty() {
        println!("No tracked GitHub packages.");
        return Ok(());
    }
    println!("Tracked packages: {}", registry.packages.len());
    for pkg in &registry.packages {
        let installed = pkg.installed_version.as_deref().unwrap_or("not installed");
        let latest = pkg.latest_version.as_deref().unwrap_or("unknown");
        let flag = if pkg.update_available {
            " [UPDATE]"
        } else {
            ""
        };
        println!("  - {} installed={installed} latest={latest}{flag}", pkg.id);
    }
    Ok(())
}

pub(crate) fn run_pkgbuild_path(paths: &AppPaths, raw_id: &str) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let pb = paths.pkgbuild_file(&repo_id);
    if !pb.is_file() {
        bail!("PKGBUILD not found for {repo_id} at {}", pb.display());
    }
    println!("{}", pb.display());
    Ok(())
}

pub(crate) fn run_remove(service: &GhpkgService, raw_id: &str, as_json: bool) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let removed = service
        .remove_tracking(&repo_id)
        .context("failed to remove tracked package")?;
    if !removed {
        bail!("package {repo_id} is not tracked");
    }
    if as_json {
        print_json(&serde_json::json!({ "ok": true, "removed": repo_id }))?;
    } else {
        println!("Stopped tracking {repo_id}.");
    }
    Ok(())
}

pub(crate) async fn run_inspect(
    service: &GhpkgService,
    raw_url: &str,
    mode: Option<TrackingMode>,
    prerelease: bool,
    as_json: bool,
) -> Result<()> {
    let repo_id: RepoId = raw_url
        .parse()
        .context("invalid github url or owner/repo")?;
    let inspection = service
        .inspect(&InspectRequest {
            repo_id,
            mode,
            include_prereleases: prerelease,
            asset_pattern: None,
        })
        .await
        .context("failed to inspect repository")?;

    if as_json {
        print_json(&inspection)?;
        return Ok(());
    }

    println!(
        "{} — {}",
        inspection.repo_info.id, inspection.repo_info.description
    );
    println!(
        "Latest: {} | Mode: {:?}",
        inspection.latest_version.as_deref().unwrap_or("none"),
        inspection.effective_mode
    );
    if let Some(ex) = &inspection.existing_pkg {
        println!("Installed locally: {} ({})", ex.name, ex.version);
    }
    if let Some(off) = &inspection.official_match {
        println!(
            "Official repo match: {}/{} ({})",
            off.repository, off.name, off.version
        );
    }
    if let Some(aur) = &inspection.aur_match {
        println!("AUR match: {} ({})", aur.name, aur.version);
    }
    println!("Install candidates:");
    for (idx, cand) in inspection.candidates.iter().enumerate() {
        let trust = match cand.checksum {
            ChecksumTrust::Verified { .. } => "SHA256 Verified",
            ChecksumTrust::Unverified => "SKIP",
            _ => "Unknown",
        };
        println!(
            "  {}. [{}] {} ({trust}) — {}",
            idx + 1,
            cand.id,
            cand.label,
            cand.reason
        );
    }
    Ok(())
}

pub(crate) async fn run_add(service: &GhpkgService, args: AddArgs) -> Result<()> {
    let repo_id: RepoId = args
        .url
        .parse()
        .context("invalid github url or owner/repo")?;
    let entry = service
        .add_or_update(&TrackRequest {
            inspect: InspectRequest {
                repo_id: repo_id.clone(),
                mode: args.mode,
                include_prereleases: args.prerelease,
                asset_pattern: args.asset_pattern,
            },
            candidate_id: args.format,
            force_pkgbuild: false,
        })
        .await
        .context("failed to add repository")?;

    let pb_path = service.paths().pkgbuild_file(&entry.id);
    if args.json {
        print_json(&serde_json::json!({
            "ok": true,
            "entry": entry,
            "pkgbuild_path": pb_path,
        }))?;
    } else {
        println!("Tracked {} ({:?}).", entry.id, entry.format);
        println!("PKGBUILD: {}", pb_path.display());
    }
    Ok(())
}

pub(crate) async fn run_check(
    service: &GhpkgService,
    target_id: Option<&str>,
    as_json: bool,
) -> Result<()> {
    let parsed_id = target_id
        .map(str::parse::<RepoId>)
        .transpose()
        .context("invalid --id repository identifier")?;
    let report = service
        .check_updates(parsed_id.as_ref())
        .await
        .context("failed to check updates")?;

    if as_json {
        print_json(&report)?;
        return Ok(());
    }
    println!(
        "Checked {} tracked package(s); {} update(s) ready.",
        report.total, report.update_count
    );
    if let Some(rl) = &report.rate_limit {
        println!("GitHub API quota: {}/{}", rl.remaining, rl.limit);
    }
    for err in &report.errors {
        eprintln!("warning: {}: {}", err.id, err.message);
    }
    Ok(())
}

pub(crate) async fn run_generate(
    service: &GhpkgService,
    raw_id: &str,
    force: bool,
    as_json: bool,
) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let outcome = service
        .regenerate(&repo_id, force)
        .await
        .context("failed to regenerate PKGBUILD")?;

    if as_json {
        print_json(&outcome)?;
        return Ok(());
    }
    match outcome {
        RegenerateOutcome::Regenerated { path, sha256 } => {
            println!("Regenerated {} (sha256: {sha256})", path.display());
        }
        RegenerateOutcome::CustomConflict { path, unified_diff } => {
            println!("Custom PKGBUILD detected at {}.", path.display());
            println!("Pass --force to replace it (a .bak backup will be saved).\n");
            println!("{unified_diff}");
        }
        _ => bail!("unexpected regeneration outcome"),
    }
    Ok(())
}

pub(crate) async fn run_set_mode(
    service: &GhpkgService,
    raw_id: &str,
    mode: TrackingMode,
    as_json: bool,
) -> Result<()> {
    let repo_id: RepoId = raw_id.parse().context("invalid repository identifier")?;
    let entry = service
        .set_mode(&repo_id, mode)
        .await
        .context("failed to switch tracking mode")?;
    if as_json {
        print_json(&entry)?;
    } else {
        println!("Switched {} to {:?}.", entry.id, entry.mode);
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let out = serde_json::to_string_pretty(value).context("failed to serialize JSON")?;
    println!("{out}");
    Ok(())
}
