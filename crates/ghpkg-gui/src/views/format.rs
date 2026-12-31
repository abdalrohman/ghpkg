//! Display formatting and desktop helper utilities shared across workbench views.

use std::path::Path;
use std::process::{Command, Stdio};

use ghpkg_core::terminal::{detect_editor, detect_terminal, launch_in_terminal};
use ghpkg_core::{BuildPhase, CandidateFormat, ChecksumTrust, RepoId, TrackingMode};
use gpui_kit::assets::IconName;

/// Lucide icon associated with a detected [`CandidateFormat`].
pub fn format_icon(format: CandidateFormat) -> IconName {
    match format {
        CandidateFormat::ArchPkg => IconName::Archive,
        CandidateFormat::BinArchive | CandidateFormat::RawBinary => IconName::Box,
        CandidateFormat::AppImage => IconName::Zap,
        CandidateFormat::Deb | CandidateFormat::Rpm => IconName::FileArchive,
        CandidateFormat::SourceCargo
        | CandidateFormat::SourceGo
        | CandidateFormat::SourceZig
        | CandidateFormat::SourcePython
        | CandidateFormat::SourceNode => IconName::Code,
        CandidateFormat::SourceMeson
        | CandidateFormat::SourceCmake
        | CandidateFormat::SourceAutotools
        | CandidateFormat::SourceMake => IconName::Wrench,
        _ => IconName::FileCode,
    }
}

/// Short display badge for a detected [`CandidateFormat`].
pub fn format_badge(format: CandidateFormat) -> &'static str {
    match format {
        CandidateFormat::ArchPkg => "pkg.tar",
        CandidateFormat::BinArchive => "binary",
        CandidateFormat::RawBinary => "raw-bin",
        CandidateFormat::AppImage => "AppImage",
        CandidateFormat::Deb => ".deb",
        CandidateFormat::Rpm => ".rpm",
        CandidateFormat::SourceMeson => "meson",
        CandidateFormat::SourceCargo => "cargo",
        CandidateFormat::SourceGo => "go",
        CandidateFormat::SourceCmake => "cmake",
        CandidateFormat::SourceZig => "zig",
        CandidateFormat::SourcePython => "python",
        CandidateFormat::SourceNode => "node",
        CandidateFormat::SourceAutotools => "autotools",
        CandidateFormat::SourceMake => "make",
        _ => "source",
    }
}

/// Short label for a [`TrackingMode`].
pub fn mode_label(mode: TrackingMode) -> &'static str {
    match mode {
        TrackingMode::Release => "Release",
        TrackingMode::GitCommit => "Git",
        _ => "Unknown",
    }
}

/// Human-readable summary of upstream checksum trust.
pub fn checksum_label(trust: &ChecksumTrust) -> &'static str {
    match trust {
        ChecksumTrust::Verified { .. } => "SHA-256 verified",
        ChecksumTrust::Unverified => "SKIP (unverified)",
        _ => "Unknown",
    }
}

/// Returns a compact `prefix...suffix` preview for verified SHA-256 digests.
pub fn short_checksum_digest(trust: &ChecksumTrust) -> Option<String> {
    match trust {
        ChecksumTrust::Verified { sha256, .. } if sha256.len() > 12 => {
            let head = &sha256[..6];
            let tail = &sha256[sha256.len() - 4..];
            Some(format!("{head}...{tail}"))
        }
        ChecksumTrust::Verified { sha256, .. } => Some(sha256.clone()),
        _ => None,
    }
}

/// Display label for one [`BuildPhase`] in the Build Console stepper.
pub fn phase_label(phase: &BuildPhase) -> &'static str {
    match phase {
        BuildPhase::Queued => "Queued",
        BuildPhase::ResolvingDeps => "Resolving deps",
        BuildPhase::AwaitingConfirmation { .. } => "Awaiting confirmation",
        BuildPhase::InstallingDeps { .. } => "Installing deps (root)",
        BuildPhase::Building => "Building (makepkg)",
        BuildPhase::InstallingPackage { .. } => "Installing package (root)",
        BuildPhase::SyncingState => "Syncing registry",
        BuildPhase::Succeeded => "Succeeded",
        BuildPhase::Failed { .. } => "Failed",
        BuildPhase::Cancelled => "Cancelled",
        _ => "Running",
    }
}

/// Step index (`0..=4`) for highlighting progress in the console phase stepper.
pub fn phase_step_index(phase: &BuildPhase) -> Option<usize> {
    match phase {
        BuildPhase::Queued
        | BuildPhase::ResolvingDeps
        | BuildPhase::AwaitingConfirmation { .. } => Some(0),
        BuildPhase::InstallingDeps { .. } => Some(1),
        BuildPhase::Building => Some(2),
        BuildPhase::InstallingPackage { .. } => Some(3),
        BuildPhase::SyncingState | BuildPhase::Succeeded => Some(4),
        _ => None,
    }
}

/// Formats a byte size into a compact human-readable string.
pub fn human_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    let val = f64::from(u32::try_from(bytes.min(u64::from(u32::MAX))).unwrap_or(u32::MAX));
    if val >= MIB {
        format!("{:.1} MiB", val / MIB)
    } else if val >= KIB {
        format!("{:.1} KiB", val / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats an optional RFC 3339 timestamp down to `YYYY-MM-DD HH:MM`.
pub fn short_timestamp(ts: Option<&str>) -> String {
    let Some(raw) = ts else {
        return "Never".to_owned();
    };
    if raw.len() >= 16 {
        format!("{} {}", &raw[0..10], &raw[11..16])
    } else {
        raw.to_owned()
    }
}

/// Opens a URL using `xdg-open` detached from the GUI process.
pub fn open_url(url: &str) {
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Opens a package directory or file manager location using `xdg-open`.
pub fn open_path(path: &Path) {
    let _ = Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Launches the user's preferred editor on `pkgbuild_path` inside a terminal if needed.
pub fn launch_editor_on_pkgbuild(
    pkgbuild_path: &Path,
    editor_override: Option<&str>,
    terminal_override: Option<&str>,
) {
    let editor = detect_editor(editor_override);
    let path_str = pkgbuild_path.to_string_lossy().into_owned();
    let base = Path::new(&editor)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(&editor);
    let is_gui = matches!(
        base,
        "code" | "zed" | "zeditor" | "codium" | "kate" | "gedit"
    );
    if is_gui {
        let _ = Command::new(&editor)
            .arg(&path_str)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return;
    }
    if let Some(term) = detect_terminal(terminal_override) {
        let cmd = vec![editor, path_str];
        let _ = launch_in_terminal(&term, &cmd);
    }
}

/// Launches `ghpkg update <repo_id>` inside the user's preferred terminal emulator.
pub fn launch_update_in_terminal(repo_id: &RepoId, terminal_override: Option<&str>) {
    if let Some(term) = detect_terminal(terminal_override) {
        let cmd = vec![
            "ghpkg".to_owned(),
            "update".to_owned(),
            repo_id.as_str().to_owned(),
        ];
        let _ = launch_in_terminal(&term, &cmd);
    }
}
