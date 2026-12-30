//! Editor and terminal emulator detection and detached launch helpers.

use std::env;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::CoreError;

const TERMINAL_FALLBACKS: &[&str] = &[
    "ghostty",
    "kitty",
    "alacritty",
    "foot",
    "wezterm",
    "konsole",
    "gnome-terminal",
    "xterm",
];

const EDITOR_FALLBACKS: &[&str] = &["nvim", "nano", "vi"];

/// Resolves the preferred editor (`override_cmd` -> `$VISUAL` -> `$EDITOR` -> fallback list).
pub fn detect_editor(override_cmd: Option<&str>) -> String {
    if let Some(cmd) = override_cmd.map(str::trim).filter(|s| !s.is_empty()) {
        return cmd.to_owned();
    }
    for key in ["VISUAL", "EDITOR"] {
        if let Ok(val) = env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    for candidate in EDITOR_FALLBACKS {
        if exists_in_path(candidate) {
            return (*candidate).to_owned();
        }
    }
    "vi".to_owned()
}

/// Resolves the preferred terminal emulator (`override_cmd` -> `$TERMINAL` -> fallback list).
pub fn detect_terminal(override_cmd: Option<&str>) -> Option<String> {
    if let Some(cmd) = override_cmd.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(cmd.to_owned());
    }
    if let Ok(val) = env::var("TERMINAL") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    TERMINAL_FALLBACKS
        .iter()
        .find(|candidate| exists_in_path(candidate))
        .map(|s| (*s).to_owned())
}

/// Builds terminal-specific argv flags to execute `cmd`.
pub fn terminal_launch_args(term: &str, cmd: &[String]) -> Vec<String> {
    let base = Path::new(term)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(term);

    let mut args = Vec::with_capacity(cmd.len() + 3);
    match base {
        "wezterm" => {
            args.push("start".to_owned());
            args.push("--".to_owned());
        }
        "gnome-terminal" => args.push("--".to_owned()),
        "foot" | "kitty" => {}
        _ => args.push("-e".to_owned()),
    }
    args.extend(cmd.iter().cloned());
    args
}

/// Spawns `cmd` inside `term` detached from the caller's stdio.
pub fn launch_in_terminal(term: &str, cmd: &[String]) -> Result<(), CoreError> {
    let args = terminal_launch_args(term, cmd);
    Command::new(term)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|err| CoreError::CommandFailed {
            program: term.to_owned(),
            message: err.to_string(),
        })
}

/// Returns `true` if `program` resolves to an executable file in `$PATH`.
pub fn exists_in_path(program: &str) -> bool {
    let p = Path::new(program);
    if p.is_absolute() {
        return p.is_file();
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| dir.join(program).is_file())
}
