//! Lightweight CLI and tray daemon entry point for `ghpkg`.

#![forbid(unsafe_code)]

mod build_cmds;
mod commands;
mod tray_cmd;

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use ghpkg_core::{AppConfig, AppPaths, GhpkgService, GitHubClient, TrackingMode};
use ghpkg_desktop::APP_NAME;

#[derive(Debug, Parser)]
#[command(
    name = APP_NAME,
    about = "Install, track, and update GitHub apps natively on Arch Linux"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ModeArg {
    Auto,
    Release,
    Git,
}

impl From<ModeArg> for Option<TrackingMode> {
    fn from(value: ModeArg) -> Self {
        match value {
            ModeArg::Auto => None,
            ModeArg::Release => Some(TrackingMode::Release),
            ModeArg::Git => Some(TrackingMode::GitCommit),
        }
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List tracked GitHub packages.
    List {
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Inspect a GitHub repository and rank install candidates.
    Inspect {
        /// GitHub URL or `owner/repo` shorthand.
        url: String,
        /// Tracking mode override.
        #[arg(long, value_enum, default_value_t = ModeArg::Auto)]
        mode: ModeArg,
        /// Include prerelease tags when querying releases.
        #[arg(long)]
        prerelease: bool,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Track a GitHub repository and generate its `PKGBUILD`.
    Add {
        /// GitHub URL or `owner/repo` shorthand.
        url: String,
        /// Tracking mode override.
        #[arg(long, value_enum, default_value_t = ModeArg::Auto)]
        mode: ModeArg,
        /// Specific candidate ID to select.
        #[arg(long)]
        format: Option<String>,
        /// Include prerelease tags when querying releases.
        #[arg(long)]
        prerelease: bool,
        /// Save an asset glob pattern for future updates.
        #[arg(long)]
        asset_pattern: Option<String>,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Track, build, and install a GitHub repository via phased `makepkg`.
    Install {
        /// GitHub URL or `owner/repo` shorthand.
        url: String,
        /// Tracking mode override.
        #[arg(long, value_enum, default_value_t = ModeArg::Auto)]
        mode: ModeArg,
        /// Specific candidate ID to select.
        #[arg(long)]
        format: Option<String>,
        /// Include prerelease tags when querying releases.
        #[arg(long)]
        prerelease: bool,
        /// Save an asset glob pattern for future updates.
        #[arg(long)]
        asset_pattern: Option<String>,
        /// Skip interactive confirmation prompt.
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Rebuild and update a tracked repository.
    Update {
        /// Tracked repository (`owner/repo`).
        id: String,
        /// Replace a `Custom PKGBUILD` (saving `PKGBUILD.bak`).
        #[arg(long)]
        force: bool,
        /// Skip interactive confirmation prompt.
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Build serially and install all pending updates in one batched transaction.
    UpdateAll {
        /// Skip interactive confirmation prompts.
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Edit a tracked repository's `PKGBUILD` in `$EDITOR`.
    Edit {
        /// Tracked repository (`owner/repo`).
        id: String,
    },
    /// Check tracked repositories for updates.
    Check {
        /// Optional single `owner/repo` to check.
        #[arg(long)]
        id: Option<String>,
        /// Send desktop notifications (delegates to running `ghpkg tray` daemon if available).
        #[arg(long)]
        notify: bool,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Regenerate the `PKGBUILD` for a tracked repository.
    Generate {
        /// Tracked repository (`owner/repo`).
        id: String,
        /// Replace a `Custom PKGBUILD` after saving `PKGBUILD.bak`.
        #[arg(long)]
        force: bool,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Switch tracking mode (`release` or `git`) for a tracked repository.
    SetMode {
        /// Tracked repository (`owner/repo`).
        id: String,
        /// Target mode.
        #[arg(value_enum)]
        mode: ModeArg,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Stop tracking a repository (optionally uninstalling the pacman package).
    Remove {
        /// Tracked repository (`owner/repo`).
        id: String,
        /// Also uninstall the installed Arch package (`pacman -Rs`).
        #[arg(long)]
        uninstall: bool,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print the active `PKGBUILD` path for a tracked repository.
    PkgbuildPath {
        /// Tracked repository (`owner/repo`).
        id: String,
    },
    /// Run the resident `StatusNotifierItem` system tray and D-Bus daemon.
    Tray,
    /// Open or focus the `ghpkg-gui` desktop workbench.
    Open {
        /// Focus the workbench on pending updates.
        #[arg(long)]
        updates: bool,
    },
    /// Print resolved XDG directories and canonical App ID.
    Paths,
    /// Generate shell completion script to stdout.
    Completions {
        /// Target shell (`bash`, `zsh`, `fish`, etc.).
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Generate roff man page (`ghpkg.1`) to stdout.
    Manpage,
    /// Configuration inspection commands.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigAction {
    /// Print active configuration.
    Show,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = AppPaths::from_env().context("failed to resolve XDG paths")?;
    let config =
        AppConfig::load_or_default(&paths.config_file()).context("failed to load configuration")?;
    dispatch(cli.command, paths, config).await
}

async fn dispatch(command: Command, paths: AppPaths, config: AppConfig) -> Result<()> {
    match command {
        Command::List { json } => commands::run_list(&paths, json),
        Command::Paths => {
            commands::run_paths(&paths);
            Ok(())
        }
        Command::Completions { shell } => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, APP_NAME, &mut std::io::stdout());
            Ok(())
        }
        Command::Manpage => {
            let man = clap_mangen::Man::new(Cli::command());
            man.render(&mut std::io::stdout())
                .context("failed to render man page")
        }
        Command::Config {
            action: ConfigAction::Show,
        } => {
            println!("{config:#?}");
            Ok(())
        }
        Command::PkgbuildPath { id } => commands::run_pkgbuild_path(&paths, &id),
        Command::Edit { id } => build_cmds::run_edit(&paths, &config, &id),
        Command::Open { updates } => tray_cmd::run_open(updates).await,
        other => dispatch_with_service(other, paths, config).await,
    }
}

async fn dispatch_with_service(command: Command, paths: AppPaths, config: AppConfig) -> Result<()> {
    let github = GitHubClient::from_env().await?;
    let service = GhpkgService::new(paths, config.clone(), github);

    match command {
        Command::Tray => tray_cmd::run_tray(service, config).await,
        Command::Inspect {
            url,
            mode,
            prerelease,
            json,
        } => commands::run_inspect(&service, &url, mode.into(), prerelease, json).await,
        Command::Add {
            url,
            mode,
            format,
            prerelease,
            asset_pattern,
            json,
        } => {
            commands::run_add(
                &service,
                commands::AddArgs {
                    url,
                    mode: mode.into(),
                    format,
                    prerelease,
                    asset_pattern,
                    json,
                },
            )
            .await
        }
        Command::Install {
            url,
            mode,
            format,
            prerelease,
            asset_pattern,
            yes,
        } => {
            build_cmds::run_install(
                &service,
                commands::AddArgs {
                    url,
                    mode: mode.into(),
                    format,
                    prerelease,
                    asset_pattern,
                    json: false,
                },
                yes,
            )
            .await
        }
        Command::Update { id, force, yes } => {
            build_cmds::run_update(&service, &id, force, yes).await
        }
        Command::UpdateAll { yes } => build_cmds::run_update_all(&service, yes).await,
        Command::Check { id, notify, json } => {
            run_check_dispatch(&service, id.as_deref(), notify, json).await
        }
        Command::Generate { id, force, json } => {
            commands::run_generate(&service, &id, force, json).await
        }
        Command::SetMode { id, mode, json } => {
            let target = match mode {
                ModeArg::Release | ModeArg::Auto => TrackingMode::Release,
                ModeArg::Git => TrackingMode::GitCommit,
            };
            commands::run_set_mode(&service, &id, target, json).await
        }
        Command::Remove {
            id,
            uninstall,
            json,
        } => run_remove_dispatch(&service, &id, uninstall, json).await,
        _ => Ok(()),
    }
}

async fn run_check_dispatch(
    service: &GhpkgService,
    id: Option<&str>,
    notify: bool,
    json: bool,
) -> Result<()> {
    if notify && !json && id.is_none() && tray_cmd::try_delegate_check(true).await {
        println!("Delegated update check to running ghpkg tray daemon.");
        return Ok(());
    }
    if notify && !json {
        let report = service.check_updates(None).await?;
        let count = u32::try_from(report.update_count).unwrap_or(u32::MAX);
        tray_cmd::send_headless_notification(count).await;
        println!(
            "Checked {} tracked package(s); {} update(s) ready.",
            report.total, report.update_count
        );
        return Ok(());
    }
    commands::run_check(service, id, json).await
}

async fn run_remove_dispatch(
    service: &GhpkgService,
    id: &str,
    uninstall: bool,
    json: bool,
) -> Result<()> {
    if uninstall {
        let repo_id: ghpkg_core::RepoId = id.parse().context("invalid repo id")?;
        if let Some(pkg) = service.store().load()?.find(&repo_id).cloned()
            && let Some(inst) = pkg
                .installed_pkgname
                .or_else(|| pkg.installed_version.as_ref().map(|_| pkg.pkgname.clone()))
        {
            let runner = ghpkg_core::BuildRunner::new(service.paths().clone());
            runner.uninstall_package(&inst).await?;
        }
    }
    commands::run_remove(service, id, json)
}
