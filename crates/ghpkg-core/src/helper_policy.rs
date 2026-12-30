//! Strict argument validation for the scoped `ghpkg-pacman-helper` Polkit binary.
//!
//! Ensures the privileged helper can only run three narrow `pacman` operations:
//! - `install-deps <dep...>` -> `pacman -S --needed --asdeps --noconfirm -- <dep...>`
//! - `install-pkg --allowed-dir <dir> <pkgfile...>` -> `pacman -U --needed --noconfirm -- <pkgfile...>`
//! - `remove-pkg <pkgname...>` -> `pacman -Rs --noconfirm -- <pkgname...>`

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Validated privileged `pacman` command ready to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HelperAction {
    /// Install missing build or runtime dependencies as `--asdeps`.
    InstallDeps(Vec<String>),
    /// Install built Arch package archives validated inside an allowed `PKGDEST` directory.
    InstallPackages(Vec<PathBuf>),
    /// Uninstall tracked package(s) with unused dependencies (`-Rs`).
    RemovePackages(Vec<String>),
}

impl HelperAction {
    /// Converts the validated action into exact `/usr/bin/pacman` CLI arguments.
    pub fn pacman_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        match self {
            Self::InstallDeps(deps) => {
                args.extend(["-S", "--needed", "--asdeps", "--noconfirm", "--"].map(str::to_owned));
                args.extend(deps.iter().cloned());
            }
            Self::InstallPackages(files) => {
                args.extend(["-U", "--needed", "--noconfirm", "--"].map(str::to_owned));
                args.extend(files.iter().map(|p| p.to_string_lossy().into_owned()));
            }
            Self::RemovePackages(pkgs) => {
                args.extend(["-Rs", "--noconfirm", "--"].map(str::to_owned));
                args.extend(pkgs.iter().cloned());
            }
        }
        args
    }
}

/// Parses and validates raw helper CLI arguments (excluding `argv[0]`).
pub fn parse_and_validate(args: &[String]) -> Result<HelperAction, String> {
    let (subcmd, rest) = args.split_first().ok_or_else(|| {
        "missing subcommand (expected install-deps, install-pkg, or remove-pkg)".to_owned()
    })?;

    match subcmd.as_str() {
        "install-deps" => {
            if rest.is_empty() {
                return Err("install-deps requires at least one dependency".to_owned());
            }
            let mut deps = Vec::with_capacity(rest.len());
            for dep in rest {
                if !is_valid_dep_spec(dep) {
                    return Err(format!("rejected invalid dependency spec: {dep:?}"));
                }
                deps.push(dep.clone());
            }
            Ok(HelperAction::InstallDeps(deps))
        }
        "install-pkg" => parse_install_pkg(rest),
        "remove-pkg" => {
            if rest.is_empty() {
                return Err("remove-pkg requires at least one package name".to_owned());
            }
            let mut pkgs = Vec::with_capacity(rest.len());
            for pkg in rest {
                if !is_valid_pkgname(pkg) {
                    return Err(format!("rejected invalid package name: {pkg:?}"));
                }
                pkgs.push(pkg.clone());
            }
            Ok(HelperAction::RemovePackages(pkgs))
        }
        other => Err(format!("unknown subcommand: {other:?}")),
    }
}

fn parse_install_pkg(rest: &[String]) -> Result<HelperAction, String> {
    let (flag, after_flag) = rest
        .split_first()
        .ok_or_else(|| "install-pkg requires --allowed-dir <dir> <pkgfile...>".to_owned())?;
    if flag != "--allowed-dir" {
        return Err("install-pkg requires --allowed-dir as first argument".to_owned());
    }
    let (allowed_raw, file_args) = after_flag
        .split_first()
        .ok_or_else(|| "missing directory value after --allowed-dir".to_owned())?;
    if file_args.is_empty() {
        return Err("install-pkg requires at least one package archive path".to_owned());
    }

    let allowed_dir = fs::canonicalize(allowed_raw)
        .map_err(|err| format!("failed to canonicalize allowed dir {allowed_raw:?}: {err}"))?;
    if !allowed_dir.is_dir() {
        return Err("allowed dir is not a directory".to_owned());
    }
    if !ends_with_ghpkg_pkgs(&allowed_dir) {
        return Err("allowed dir must end with ghpkg/pkgs".to_owned());
    }

    let mut validated = Vec::with_capacity(file_args.len());
    for raw in file_args {
        if raw.starts_with('-') {
            return Err(format!("rejected flag-like package path: {raw:?}"));
        }
        let canon = fs::canonicalize(raw)
            .map_err(|err| format!("failed to canonicalize package path {raw:?}: {err}"))?;
        if !canon.starts_with(&allowed_dir) {
            return Err(format!(
                "package path escapes allowed directory: {}",
                canon.display()
            ));
        }
        if !canon.is_file() {
            return Err(format!(
                "package path is not a regular file: {}",
                canon.display()
            ));
        }
        if !is_arch_pkg_archive(&canon) {
            return Err(format!(
                "package path is not an Arch package archive: {}",
                canon.display()
            ));
        }
        validated.push(canon);
    }
    Ok(HelperAction::InstallPackages(validated))
}

fn ends_with_ghpkg_pkgs(path: &Path) -> bool {
    let parts: Vec<&str> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();
    matches!(parts.as_slice(), [.., "ghpkg", "pkgs"])
}

fn is_arch_pkg_archive(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    name.ends_with(".pkg.tar.zst") || name.ends_with(".pkg.tar.xz") || name.ends_with(".pkg.tar.gz")
}

/// Validates a strict Arch package name (no leading `-`, no version operator, no path separators).
pub fn is_valid_pkgname(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'+' | b'-'))
}

/// Validates an Arch dependency specifier (allows `>=`, `<=`, `=`, `>`, `<`, `:`).
pub fn is_valid_dep_spec(spec: &str) -> bool {
    !spec.is_empty()
        && !spec.starts_with('-')
        && spec.len() <= 192
        && spec.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'@' | b'.' | b'_' | b'+' | b'-' | b'>' | b'<' | b'=' | b':'
                )
        })
}
