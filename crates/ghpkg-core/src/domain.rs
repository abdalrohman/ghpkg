//! Core domain types for tracked GitHub packages and install candidates.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

const MAX_SEGMENT_LEN: usize = 100;

/// Validated `owner/repo` identifier for a GitHub repository.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RepoId {
    owner: String,
    repo: String,
    canonical: String,
}

impl RepoId {
    /// Constructs a validated `RepoId` from separate `owner` and `repo` segments.
    pub fn new(owner: &str, repo: &str) -> Result<Self, CoreError> {
        let raw = format!("{owner}/{repo}");
        let owner_clean = validate_segment(owner, &raw)?;
        let repo_trimmed = repo.strip_suffix(".git").unwrap_or(repo);
        let repo_clean = validate_segment(repo_trimmed, &raw)?;
        let canonical = format!("{owner_clean}/{repo_clean}");
        Ok(Self {
            owner: owner_clean,
            repo: repo_clean,
            canonical,
        })
    }

    /// Returns the GitHub owner segment.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Returns the GitHub repository name segment.
    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// Returns the canonical `owner/repo` string.
    pub fn as_str(&self) -> &str {
        &self.canonical
    }

    /// Returns the filesystem-safe `<owner>__<repo>` directory slug.
    pub fn slug(&self) -> String {
        format!("{}__{}", self.owner, self.repo)
    }

    /// Case-insensitive comparison matching GitHub repository identity rules.
    pub fn eq_ignore_ascii_case(&self, other: &str) -> bool {
        self.canonical.eq_ignore_ascii_case(other.trim())
    }
}

impl fmt::Display for RepoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical)
    }
}

impl FromStr for RepoId {
    type Err = CoreError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
            return Err(CoreError::InvalidRepoId {
                input: raw.to_owned(),
            });
        }

        let path = if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
            rest
        } else if let Some(rest) = trimmed.strip_prefix("https://www.github.com/") {
            rest
        } else if let Some(rest) = trimmed.strip_prefix("github.com/") {
            rest
        } else if trimmed.contains("://") || trimmed.starts_with("git@") {
            return Err(CoreError::InvalidRepoId {
                input: raw.to_owned(),
            });
        } else {
            trimmed
        };

        let mut parts = path.split('/').filter(|part| !part.is_empty());
        let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
            return Err(CoreError::InvalidRepoId {
                input: raw.to_owned(),
            });
        };

        let repo_clean = repo.split(['?', '#']).next().unwrap_or(repo);
        let owner_clean = validate_segment(owner, raw)?;
        let repo_no_git = repo_clean.strip_suffix(".git").unwrap_or(repo_clean);
        let repo_final = validate_segment(repo_no_git, raw)?;

        Ok(Self {
            canonical: format!("{owner_clean}/{repo_final}"),
            owner: owner_clean,
            repo: repo_final,
        })
    }
}

impl TryFrom<String> for RepoId {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<RepoId> for String {
    fn from(value: RepoId) -> Self {
        value.canonical
    }
}

fn validate_segment(segment: &str, raw_input: &str) -> Result<String, CoreError> {
    let clean = segment.trim();
    let valid_len = !clean.is_empty() && clean.len() <= MAX_SEGMENT_LEN;
    let first_valid = clean
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric);
    let no_dotdot = !clean.contains("..");
    let chars_valid = clean
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));

    if valid_len && first_valid && no_dotdot && chars_valid {
        Ok(clean.to_owned())
    } else {
        Err(CoreError::InvalidRepoId {
            input: raw_input.to_owned(),
        })
    }
}

/// Upstream tracking channel for a **Tracked Package**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TrackingMode {
    /// Track tagged GitHub releases.
    #[default]
    Release,
    /// Track the latest commit on the configured branch.
    GitCommit,
}

/// Verification state for an **Install Candidate**'s upstream checksum.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChecksumTrust {
    /// Upstream cryptographic SHA-256 digest was found and recorded.
    Verified {
        /// Lowercase hex-encoded SHA-256 digest.
        sha256: String,
    },
    /// No upstream checksum file was available; `makepkg` uses `SKIP`.
    #[default]
    Unverified,
}

/// Packaging format detected for an **Install Candidate**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CandidateFormat {
    /// Native Arch Linux package archive (`.pkg.tar.*`).
    ArchPkg,
    /// Prebuilt Linux binary archive (`.tar.*`, `.zip`).
    BinArchive,
    /// Standalone Linux executable binary.
    RawBinary,
    /// Portable `AppImage` executable.
    AppImage,
    /// Debian package (`.deb`) repacked for Arch.
    Deb,
    /// RPM package (`.rpm`) repacked for Arch.
    Rpm,
    /// Build from source via Meson.
    SourceMeson,
    /// Build from source via Cargo / Rust.
    SourceCargo,
    /// Build from source via Go.
    SourceGo,
    /// Build from source via `CMake`.
    SourceCmake,
    /// Build from source via Zig.
    SourceZig,
    /// Build from source via Python (`pyproject.toml` / `setup.py`).
    SourcePython,
    /// Build from source via Node / Bun / pnpm / yarn.
    SourceNode,
    /// Build from source via Autotools.
    SourceAutotools,
    /// Build from source via Make.
    SourceMake,
}

/// Persistent per-package overrides that survive `PKGBUILD` regeneration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PackageOverrides {
    /// Additional runtime dependencies merged into `depends`.
    #[serde(default)]
    pub extra_depends: Vec<String>,
    /// Additional build-time dependencies merged into `makedepends`.
    #[serde(default)]
    pub extra_makedepends: Vec<String>,
    /// Additional flags appended to the detected build command.
    #[serde(default)]
    pub extra_build_flags: Vec<String>,
}

/// Persisted metadata for a single **Tracked Package**.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedPackage {
    /// Canonical `owner/repo` identifier.
    pub id: RepoId,
    /// GitHub repository owner.
    pub owner: String,
    /// GitHub repository name.
    pub repo: String,
    /// Canonical HTTPS GitHub repository URL.
    pub url: String,
    /// Short upstream repository description.
    #[serde(default)]
    pub description: String,
    /// Upstream SPDX license string, if known.
    #[serde(default)]
    pub license: Option<String>,
    /// Tracked Git branch name.
    pub branch: String,
    /// Generated Arch package name (e.g. `foo-ghpkg` or `foo-ghpkg-git`).
    pub pkgname: String,
    /// Currently installed matching Arch package name, if any.
    #[serde(default)]
    pub installed_pkgname: Option<String>,
    /// Currently installed Arch package version, if any.
    #[serde(default)]
    pub installed_version: Option<String>,
    /// Currently installed Git commit SHA, if tracked in Git mode.
    #[serde(default)]
    pub installed_commit: Option<String>,
    /// Upstream tracking channel (`release` or `git_commit`).
    #[serde(default)]
    pub mode: TrackingMode,
    /// Whether prereleases are considered during release checks.
    #[serde(default)]
    pub include_prereleases: bool,
    /// Optional saved glob/pattern to match the preferred release asset on updates.
    #[serde(default)]
    pub asset_pattern: Option<String>,
    /// Selected install candidate format.
    pub format: CandidateFormat,
    /// Stable identifier of the selected candidate.
    pub candidate_id: String,
    /// Selected release asset or source archive filename.
    #[serde(default)]
    pub asset_name: Option<String>,
    /// HTTPS download URL or `git+https://...` source URL.
    pub asset_url: String,
    /// Checksum trust state for the selected candidate.
    #[serde(default)]
    pub checksum: ChecksumTrust,
    /// Latest detected upstream version label (tag or short commit SHA).
    #[serde(default)]
    pub latest_version: Option<String>,
    /// Latest upstream release tag, if applicable.
    #[serde(default)]
    pub latest_tag: Option<String>,
    /// Latest upstream Git commit SHA, if known.
    #[serde(default)]
    pub latest_commit: Option<String>,
    /// Cached GitHub release API `ETag` for conditional requests.
    #[serde(default)]
    pub release_etag: Option<String>,
    /// Cached GitHub commit API `ETag` for conditional requests.
    #[serde(default)]
    pub commit_etag: Option<String>,
    /// Whether an update is available relative to the installed Arch package.
    #[serde(default)]
    pub update_available: bool,
    /// SHA-256 of the last generated `PKGBUILD` (used to auto-detect custom edits).
    #[serde(default)]
    pub generated_pkgbuild_sha256: Option<String>,
    /// Last upstream version for which a desktop notification was sent.
    #[serde(default)]
    pub last_notified_version: Option<String>,
    /// RFC 3339 UTC timestamp of the last update check.
    #[serde(default)]
    pub last_checked: Option<String>,
    /// Persistent user overrides surviving regeneration.
    #[serde(default)]
    pub overrides: PackageOverrides,
}
