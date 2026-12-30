//! `LC_ALL=C` pacman and `vercmp` CLI integration and pure parsers.
//!
//! Uses Arch CLI tools instead of linking `libalpm.so` directly to avoid soname ABI breakage
//! across rolling Arch Linux upgrades.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::domain::RepoId;
use crate::error::CoreError;

const DEFAULT_DB_LOCK_PATH: &str = "/var/lib/pacman/db.lck";

/// Metadata for an already-installed local Arch package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingPacmanPkg {
    /// Local package name.
    pub name: String,
    /// Installed package version string.
    pub version: String,
    /// Upstream URL recorded in the package metadata.
    pub url: String,
    /// Runtime dependency entries (`Depends On`).
    pub depends: Vec<String>,
    /// Optional dependency entries (`Optional Deps`, without `[installed]` annotations).
    pub optdepends: Vec<String>,
    /// Virtual provisions (`Provides`).
    pub provides: Vec<String>,
}

/// Summary of a matching package in configured Arch Linux sync repositories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialRepoMatch {
    /// Sync repository name (e.g. `extra`, `multilib`).
    pub repository: String,
    /// Package name in the sync repository.
    pub name: String,
    /// Available package version in the sync repository.
    pub version: String,
}

/// Summary of a matching package returned by the AUR RPC v5 API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AurPackageInfo {
    /// AUR package name.
    pub name: String,
    /// Current AUR package version.
    pub version: String,
    /// Upstream URL registered on AUR.
    pub url: Option<String>,
}

/// Parses `LC_ALL=C pacman -Qi` output into structured records.
pub fn parse_pacman_qi_blocks(output: &str) -> Vec<BTreeMap<String, String>> {
    let mut records = Vec::new();
    for block in output
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty())
    {
        let mut record = BTreeMap::new();
        let mut current_key: Option<String> = None;
        for line in block.lines() {
            if let Some((key, value)) = split_pacman_field(line) {
                let key_string = key.to_owned();
                record.insert(key_string.clone(), value.to_owned());
                current_key = Some(key_string);
            } else if let Some(ref key) = current_key
                && let Some(prev) = record.get_mut(key)
            {
                prev.push('\n');
                prev.push_str(line.trim());
            }
        }
        if !record.is_empty() {
            records.push(record);
        }
    }
    records
}

/// Parses `LC_ALL=C pacman -Si <pkg>` output into an [`OfficialRepoMatch`].
pub fn parse_pacman_si_summary(output: &str) -> Option<OfficialRepoMatch> {
    let block = parse_pacman_qi_blocks(output).into_iter().next()?;
    let repository = block.get("Repository")?.trim().to_owned();
    let name = block.get("Name")?.trim().to_owned();
    let version = block.get("Version")?.trim().to_owned();
    if repository.is_empty() || name.is_empty() {
        return None;
    }
    Some(OfficialRepoMatch {
        repository,
        name,
        version,
    })
}

/// Pure-Rust fallback version comparator used when `vercmp` is unavailable.
pub fn pure_vercmp(left: &str, right: &str) -> Ordering {
    let lhs = tokenize_version(left);
    let rhs = tokenize_version(right);
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        let ord = a.cmp(b);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    lhs.len().cmp(&rhs.len())
}

#[derive(Debug, PartialEq, Eq)]
enum VersionToken {
    Alpha(String),
    Num(u128),
}

impl Ord for VersionToken {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Num(a), Self::Num(b)) => a.cmp(b),
            (Self::Alpha(a), Self::Alpha(b)) => a.cmp(b),
            (Self::Num(_), Self::Alpha(_)) => Ordering::Greater,
            (Self::Alpha(_), Self::Num(_)) => Ordering::Less,
        }
    }
}

impl PartialOrd for VersionToken {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn tokenize_version(ver: &str) -> Vec<VersionToken> {
    let mut tokens = Vec::new();
    let bytes = ver.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_digit() {
            let start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            let num = ver[start..idx].parse::<u128>().unwrap_or(0);
            tokens.push(VersionToken::Num(num));
        } else if b.is_ascii_alphabetic() {
            let start = idx;
            while idx < bytes.len() && bytes[idx].is_ascii_alphabetic() {
                idx += 1;
            }
            tokens.push(VersionToken::Alpha(ver[start..idx].to_ascii_lowercase()));
        } else {
            idx += 1;
        }
    }
    tokens
}

fn split_pacman_field(line: &str) -> Option<(&str, &str)> {
    let (lhs, rhs) = line.split_once(':')?;
    let trimmed_key = lhs.trim();
    if trimmed_key.is_empty() || lhs.starts_with("  ") {
        return None;
    }
    if !trimmed_key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'-'))
    {
        return None;
    }
    Some((trimmed_key, rhs.trim()))
}

fn split_dep_tokens(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "None" {
        return Vec::new();
    }
    trimmed
        .split_whitespace()
        .filter(|tok| *tok != "None")
        .map(str::to_owned)
        .collect()
}

fn parse_optdepends(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "None" {
        return Vec::new();
    }
    trimmed
        .lines()
        .map(|line| {
            let line = line.trim();
            line.split_once("[installed")
                .map_or(line, |(head, _)| head.trim())
                .to_owned()
        })
        .filter(|item| !item.is_empty() && item != "None")
        .collect()
}

/// Checks whether the local pacman database lock file currently exists.
pub fn is_db_locked() -> bool {
    Path::new(DEFAULT_DB_LOCK_PATH).exists()
}

/// Finds an already-installed local Arch package matching the GitHub repo URL or base name.
pub async fn find_existing_package(repo_id: &RepoId, base_name: &str) -> Option<ExistingPacmanPkg> {
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .arg("-Qi")
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let target_url = format!("https://github.com/{repo_id}").to_ascii_lowercase();
    let lower_base = base_name.to_ascii_lowercase();
    let candidate_names = [
        lower_base.clone(),
        format!("{lower_base}-git"),
        format!("{lower_base}-bin"),
        format!("{lower_base}-ghpkg"),
        format!("{lower_base}-ghpkg-git"),
    ];

    for rec in parse_pacman_qi_blocks(&stdout) {
        let name = rec.get("Name").map_or("", String::as_str);
        let url_raw = rec.get("URL").map_or("", String::as_str);
        let url_norm = url_raw
            .trim()
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .to_ascii_lowercase();

        let name_lower = name.to_ascii_lowercase();
        if url_norm == target_url || candidate_names.contains(&name_lower) {
            return Some(ExistingPacmanPkg {
                name: name.to_owned(),
                version: rec.get("Version").cloned().unwrap_or_default(),
                url: url_raw.to_owned(),
                depends: rec
                    .get("Depends On")
                    .map_or_else(Vec::new, |v| split_dep_tokens(v)),
                optdepends: rec
                    .get("Optional Deps")
                    .map_or_else(Vec::new, |v| parse_optdepends(v)),
                provides: rec
                    .get("Provides")
                    .map_or_else(Vec::new, |v| split_dep_tokens(v)),
            });
        }
    }
    None
}

/// Queries the first installed package name/version from a priority-ordered list of names.
pub async fn query_installed_version(pkgnames: &[String]) -> Option<(String, String)> {
    for name in pkgnames {
        if name.trim().is_empty() {
            continue;
        }
        let Ok(output) = Command::new("pacman")
            .env("LC_ALL", "C")
            .args(["-Q", name])
            .output()
            .await
        else {
            continue;
        };
        if output.status.success() {
            let line = String::from_utf8_lossy(&output.stdout);
            let mut parts = line.split_whitespace();
            if let (Some(pkg), Some(ver)) = (parts.next(), parts.next()) {
                return Some((pkg.to_owned(), ver.to_owned()));
            }
        }
    }
    None
}

/// Checks configured sync databases (no root required) for an existing official package.
pub async fn query_sync_package(base_name: &str) -> Option<OfficialRepoMatch> {
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .args(["-Si", base_name])
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_pacman_si_summary(&stdout)
}

/// Returns dependencies from `deps` that are currently missing according to `pacman -T`.
pub async fn check_missing_deps(deps: &[String]) -> Result<Vec<String>, CoreError> {
    if deps.is_empty() {
        return Ok(Vec::new());
    }
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .arg("-T")
        .args(deps)
        .output()
        .await
        .map_err(|err| CoreError::CommandFailed {
            program: "pacman".to_owned(),
            message: err.to_string(),
        })?;

    if output.status.success() {
        return Ok(Vec::new());
    }
    if output.status.code() == Some(127) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Ok(stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(CoreError::CommandFailed {
        program: "pacman".to_owned(),
        message: stderr.trim().to_owned(),
    })
}

/// Compares two Arch package versions using `vercmp`, falling back to [`pure_vercmp`].
pub async fn compare_versions(left: &str, right: &str) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    let Ok(output) = Command::new("vercmp")
        .env("LC_ALL", "C")
        .args([left, right])
        .output()
        .await
    else {
        return pure_vercmp(left, right);
    };
    if output.status.success()
        && let Ok(val) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<i32>()
    {
        return val.cmp(&0);
    }
    pure_vercmp(left, right)
}

/// Resolves locally installed `.pc` pkg-config names to their owning Arch packages via `pacman -Qo`.
pub async fn resolve_local_pc_owners(pc_names: &[String]) -> Vec<String> {
    let mut owners = Vec::new();
    for name in pc_names {
        let filename = format!("{name}.pc");
        let candidates = [
            Path::new("/usr/lib/pkgconfig").join(&filename),
            Path::new("/usr/share/pkgconfig").join(&filename),
        ];
        for candidate in candidates {
            if !candidate.exists() {
                continue;
            }
            let Ok(output) = Command::new("pacman")
                .env("LC_ALL", "C")
                .args(["-Qoq", &candidate.to_string_lossy()])
                .output()
                .await
            else {
                continue;
            };
            if output.status.success() {
                for line in String::from_utf8_lossy(&output.stdout).lines() {
                    let pkg = line.trim();
                    if !pkg.is_empty() && !owners.iter().any(|existing| existing == pkg) {
                        owners.push(pkg.to_owned());
                    }
                }
                break;
            }
        }
    }
    owners
}
