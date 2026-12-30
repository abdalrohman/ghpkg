//! Ranked detection of **Install Candidates** from GitHub releases and build manifests.

use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::ARCH;

use serde::{Deserialize, Serialize};

use crate::domain::{CandidateFormat, ChecksumTrust, TrackingMode};
use crate::github::{CommitInfo, ReleaseAsset, ReleaseInfo, RepoInfo};

const IGNORED_EXTENSIONS: &[&str] = &[
    ".sha256",
    ".sha256sum",
    ".sha512",
    ".sha512sum",
    ".sha1",
    ".md5",
    ".sig",
    ".asc",
    ".minisig",
    ".sbom",
    ".spdx",
    ".json",
    ".txt",
    ".zsync",
    ".blockmap",
    ".yml",
    ".yaml",
];

const NON_LINUX_TOKENS: &[&str] = &[
    "windows",
    "win32",
    "win64",
    "win-x64",
    "win-arm64",
    "mingw",
    "msvc",
    "darwin",
    "macos",
    "osx",
    "apple-darwin",
    "freebsd",
    "openbsd",
    "netbsd",
    "android",
    "ios",
];

const NON_LINUX_EXTENSIONS: &[&str] = &[
    ".exe", ".msi", ".msix", ".dmg", ".pkg", ".apk", ".ipa", ".cab",
];
const LINUX_TOKENS: &[&str] = &["linux", "unknown-linux", "musl", "gnu", "appimage"];
const OTHER_ARCH_TOKENS: &[&str] = &[
    "i386", "i686", "x86_32", "386", "armv7", "armv6", "armhf", "armel", "ppc64", "s390x",
    "riscv64", "mips", "loong64",
];

const BUILD_SYSTEM_ORDER: &[(CandidateFormat, &[&str], &str)] = &[
    (
        CandidateFormat::SourceMeson,
        &["meson.build"],
        "Build from source (Meson)",
    ),
    (
        CandidateFormat::SourceCargo,
        &["Cargo.toml"],
        "Build from source (Rust / Cargo)",
    ),
    (
        CandidateFormat::SourceGo,
        &["go.mod"],
        "Build from source (Go)",
    ),
    (
        CandidateFormat::SourceCmake,
        &["CMakeLists.txt"],
        "Build from source (CMake)",
    ),
    (
        CandidateFormat::SourceZig,
        &["build.zig"],
        "Build from source (Zig)",
    ),
    (
        CandidateFormat::SourcePython,
        &["pyproject.toml", "setup.py"],
        "Build from source (Python)",
    ),
    (
        CandidateFormat::SourceNode,
        &["package.json"],
        "Build from source (Node / Bun)",
    ),
    (
        CandidateFormat::SourceAutotools,
        &["configure.ac", "configure"],
        "Build from source (Autotools)",
    ),
    (
        CandidateFormat::SourceMake,
        &["GNUmakefile", "Makefile", "makefile"],
        "Build from source (Make)",
    ),
];

/// Upstream origin kind for an **Install Candidate**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceKind {
    /// Prebuilt downloadable release asset.
    ReleaseAsset,
    /// Source archive from a tagged release.
    ReleaseSource,
    /// Live Git branch checkout.
    Git,
}

/// A ranked installable option detected for a GitHub repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallCandidate {
    /// Stable candidate identifier (e.g. `arch_pkg:foo.pkg.tar.zst` or `source_cargo:release`).
    pub id: String,
    /// Candidate packaging format.
    pub format: CandidateFormat,
    /// Human-readable short label.
    pub label: String,
    /// Source origin category.
    pub source_kind: SourceKind,
    /// Asset or archive filename.
    pub asset_name: String,
    /// HTTPS download URL or `git+https://...` URL.
    pub asset_url: String,
    /// Upstream checksum verification state.
    pub checksum: ChecksumTrust,
    /// Ranking score (higher is preferred).
    pub score: i32,
    /// Explanation shown in the UI/CLI.
    pub reason: String,
}

/// Input bundle for [`detect_candidates`].
#[derive(Debug, Clone)]
pub struct DetectionInput<'a> {
    /// Core repository metadata.
    pub repo_info: &'a RepoInfo,
    /// Latest matching release metadata, if available.
    pub release: Option<&'a ReleaseInfo>,
    /// Latest branch commit metadata, if available.
    pub commit: Option<&'a CommitInfo>,
    /// Filenames present at the repository root.
    pub root_files: &'a [String],
    /// Parsed SHA-256 digests keyed by asset filename.
    pub checksums: &'a BTreeMap<String, String>,
    /// Optional explicit tracking mode override.
    pub mode: Option<TrackingMode>,
    /// Optional saved asset glob pattern to boost matching assets across updates.
    pub asset_pattern: Option<&'a str>,
}

/// Returns the normalized Arch Linux architecture string for the host.
pub fn host_arch() -> &'static str {
    ARCH
}

/// Returns `true` if `asset_name` is a checksum manifest file worth downloading.
pub fn is_checksum_asset(asset_name: &str) -> bool {
    let low = asset_name.to_ascii_lowercase();
    if low.ends_with(".sha256") || low.ends_with(".sha256sum") {
        return true;
    }
    let stem = low.strip_suffix(".txt").unwrap_or(&low);
    stem.starts_with("sha256sum") || stem.starts_with("checksum") || stem.starts_with("shasum")
}

/// Parses downloaded checksum manifest text files into `{asset_name: lowercase_sha256}`.
pub fn parse_checksums(
    assets: &[ReleaseAsset],
    checksum_texts: &[(String, String)],
) -> BTreeMap<String, String> {
    let asset_names: BTreeSet<&str> = assets.iter().map(|a| a.name.as_str()).collect();
    let mut map = BTreeMap::new();

    for (source_name, body) in checksum_texts {
        let low = source_name.to_ascii_lowercase();
        let per_asset_base = source_name
            .strip_suffix(".sha256sum")
            .or_else(|| source_name.strip_suffix(".sha256"))
            .or_else(|| {
                if low.ends_with(".sha256") {
                    Some(&source_name[..source_name.len() - 7])
                } else {
                    None
                }
            });

        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((digest, fname)) = parse_sha256_line(trimmed) {
                let cleaned = fname
                    .trim_start_matches('*')
                    .trim_start_matches("./")
                    .rsplit('/')
                    .next()
                    .unwrap_or(fname);
                if asset_names.contains(cleaned) {
                    map.insert(cleaned.to_owned(), digest);
                } else if let Some(base) = per_asset_base
                    && asset_names.contains(base)
                {
                    map.insert(base.to_owned(), digest);
                }
            } else if is_hex_sha256(trimmed)
                && let Some(base) = per_asset_base
                && asset_names.contains(base)
            {
                map.insert(base.to_owned(), trimmed.to_ascii_lowercase());
            }
        }
    }
    map
}

/// Detects build systems present at the repository root in priority order.
pub fn detect_build_systems(root_files: &[String]) -> Vec<(CandidateFormat, &'static str)> {
    let present: BTreeSet<&str> = root_files.iter().map(String::as_str).collect();
    let mut detected = Vec::new();
    for (fmt, markers, label) in BUILD_SYSTEM_ORDER {
        if markers.iter().any(|marker| present.contains(marker)) {
            detected.push((*fmt, *label));
        }
    }
    detected
}

/// Detects the Node package manager from repository lockfiles.
pub fn detect_node_pm(root_files: &[String]) -> &'static str {
    let present: BTreeSet<&str> = root_files.iter().map(String::as_str).collect();
    if present.contains("bun.lock") || present.contains("bun.lockb") {
        "bun"
    } else if present.contains("pnpm-lock.yaml") {
        "pnpm"
    } else if present.contains("yarn.lock") {
        "yarn"
    } else {
        "npm"
    }
}

/// Case-insensitive glob matcher supporting `*` and `?` wildcards.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    let pat_chars: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let input_chars: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0;

    while ti < input_chars.len() {
        if pi < pat_chars.len() && (pat_chars[pi] == '?' || pat_chars[pi] == input_chars[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat_chars.len() && pat_chars[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < pat_chars.len() && pat_chars[pi] == '*' {
        pi += 1;
    }
    pi == pat_chars.len()
}

/// Produces ranked **Install Candidates** honoring mode, checksums, and saved asset patterns.
///
/// Release ranking order:
/// `ArchPkg > BinArchive > RawBinary > AppImage > Deb > Rpm > Source Release > Source Git`.
pub fn detect_candidates(input: &DetectionInput<'_>) -> Vec<InstallCandidate> {
    let target_arch = host_arch();
    let build_systems = detect_build_systems(input.root_files);
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();

    let git_only = input.mode == Some(TrackingMode::GitCommit);
    if !git_only && let Some(release) = input.release {
        collect_release_candidates(
            input,
            release,
            target_arch,
            &build_systems,
            &mut candidates,
            &mut seen,
        );
    }

    if let Some(commit) = input.commit
        && (git_only || candidates.is_empty() || !build_systems.is_empty())
    {
        collect_git_candidates(
            input,
            commit,
            &build_systems,
            git_only,
            &mut candidates,
            &mut seen,
        );
    }

    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    candidates
}

fn collect_release_candidates(
    input: &DetectionInput<'_>,
    release: &ReleaseInfo,
    target_arch: &str,
    build_systems: &[(CandidateFormat, &'static str)],
    candidates: &mut Vec<InstallCandidate>,
    seen: &mut BTreeSet<String>,
) {
    let mut source_tarball: Option<&ReleaseAsset> = None;

    for asset in &release.assets {
        if let Some(mut cand) = classify_asset(asset, input, target_arch, !build_systems.is_empty())
        {
            if seen.insert(cand.id.clone()) {
                if let Some(pattern) = input.asset_pattern
                    && glob_matches(pattern, &cand.asset_name)
                {
                    cand.score += 25;
                }
                candidates.push(cand);
            }
        } else if is_source_like_tarball(
            &asset.name,
            input.repo_info.id.repo(),
            &release.tag_name,
            target_arch,
        ) && source_tarball.is_none()
        {
            source_tarball = Some(asset);
        }
    }

    let owner = input.repo_info.id.owner();
    let repo = input.repo_info.id.repo();
    for (idx, (fmt, label)) in build_systems.iter().enumerate() {
        let (asset_name, asset_url, checksum, reason) = if let Some(src) = source_tarball {
            let trust = checksum_for(&src.name, input.checksums);
            (
                src.name.clone(),
                src.download_url.clone(),
                trust,
                format!("{label} using release tarball {}", src.name),
            )
        } else {
            let tag = &release.tag_name;
            (
                format!("{repo}-{tag}.tar.gz"),
                format!("https://github.com/{owner}/{repo}/archive/refs/tags/{tag}.tar.gz"),
                ChecksumTrust::Unverified,
                format!("{label} from tag {tag}"),
            )
        };
        let bonus = i32::from(matches!(checksum, ChecksumTrust::Verified { .. })) * 4;
        let base_score = if idx == 0 { 70 } else { 58 };
        let id = format!("{}:release", format_slug(*fmt));
        if seen.insert(id.clone()) {
            candidates.push(InstallCandidate {
                id,
                format: *fmt,
                label: format!("{label} (Release)"),
                source_kind: SourceKind::ReleaseSource,
                asset_name,
                asset_url,
                checksum,
                score: base_score + bonus,
                reason,
            });
        }
    }
}

fn collect_git_candidates(
    input: &DetectionInput<'_>,
    commit: &CommitInfo,
    build_systems: &[(CandidateFormat, &'static str)],
    git_only: bool,
    candidates: &mut Vec<InstallCandidate>,
    seen: &mut BTreeSet<String>,
) {
    let owner = input.repo_info.id.owner();
    let repo = input.repo_info.id.repo();
    let branch = if commit.branch.is_empty() {
        input.repo_info.default_branch.as_str()
    } else {
        commit.branch.as_str()
    };
    let git_url = format!("git+https://github.com/{owner}/{repo}.git#branch={branch}");

    if build_systems.is_empty() && git_only {
        let id = "source_make:git".to_owned();
        if seen.insert(id.clone()) {
            candidates.push(InstallCandidate {
                id,
                format: CandidateFormat::SourceMake,
                label: "Build from source (Make / Git)".to_owned(),
                source_kind: SourceKind::Git,
                asset_name: format!("{repo} ({branch})"),
                asset_url: git_url,
                checksum: ChecksumTrust::Unverified,
                score: 95,
                reason: format!("Generic Makefile build from branch '{branch}'"),
            });
        }
        return;
    }

    for (idx, (fmt, label)) in build_systems.iter().enumerate() {
        let penalty = i32::try_from(idx).unwrap_or(0) * 6;
        let base = if git_only { 120 } else { 62 };
        let id = format!("{}:git", format_slug(*fmt));
        if seen.insert(id.clone()) {
            candidates.push(InstallCandidate {
                id,
                format: *fmt,
                label: format!("{label} (Latest Commit)"),
                source_kind: SourceKind::Git,
                asset_name: format!("{repo} ({branch})"),
                asset_url: git_url.clone(),
                checksum: ChecksumTrust::Unverified,
                score: base - penalty,
                reason: format!("{label} from branch '{branch}'"),
            });
        }
    }
}

fn classify_asset(
    asset: &ReleaseAsset,
    input: &DetectionInput<'_>,
    target_arch: &str,
    has_build_system: bool,
) -> Option<InstallCandidate> {
    let low = asset.name.to_ascii_lowercase();
    if is_checksum_asset(&asset.name)
        || IGNORED_EXTENSIONS.iter().any(|ext| low.ends_with(ext))
        || NON_LINUX_EXTENSIONS.iter().any(|ext| low.ends_with(ext))
        || has_token(&low, NON_LINUX_TOKENS)
    {
        return None;
    }

    let (compatible, arch_explicit) = arch_compatibility(&low, target_arch);
    if !compatible {
        return None;
    }

    let has_linux = has_token(&low, LINUX_TOKENS);
    let (format, label, base_score, reason) = match_asset_format(
        &asset.name,
        &low,
        has_linux,
        arch_explicit,
        has_build_system,
    )?;
    let checksum = checksum_for(&asset.name, input.checksums);
    let verified_bonus = i32::from(matches!(checksum, ChecksumTrust::Verified { .. })) * 4;
    let arch_bonus = i32::from(arch_explicit) * 2;

    Some(InstallCandidate {
        id: format!("{}:{}", format_slug(format), asset.name),
        format,
        label: label.to_owned(),
        source_kind: SourceKind::ReleaseAsset,
        asset_name: asset.name.clone(),
        asset_url: asset.download_url.clone(),
        checksum,
        score: base_score + arch_bonus + verified_bonus,
        reason,
    })
}

fn match_asset_format(
    name: &str,
    low: &str,
    has_linux: bool,
    arch_explicit: bool,
    has_build_system: bool,
) -> Option<(CandidateFormat, &'static str, i32, String)> {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(std::ffi::OsStr::to_str);

    if [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz"]
        .iter()
        .any(|suffix| low.ends_with(suffix))
    {
        return Some((
            CandidateFormat::ArchPkg,
            "Arch Package (.pkg.tar)",
            115,
            format!("Native Arch package asset ({name})"),
        ));
    }
    if [".tar.gz", ".tgz", ".tar.xz", ".tar.zst", ".tar.bz2", ".zip"]
        .iter()
        .any(|suffix| low.ends_with(suffix))
    {
        return if has_linux || arch_explicit {
            let musl_penalty = i32::from(low.contains("musl") && !low.contains("gnu"));
            Some((
                CandidateFormat::BinArchive,
                "Prebuilt Archive",
                96 - musl_penalty,
                format!("Linux prebuilt archive ({name})"),
            ))
        } else if has_build_system {
            None
        } else {
            Some((
                CandidateFormat::BinArchive,
                "Archive (.tar/.zip)",
                88,
                format!("Release archive ({name})"),
            ))
        };
    }
    if (ext.is_some_and(|e| e.eq_ignore_ascii_case("bin")) || !name.contains('.'))
        && (has_linux || arch_explicit)
    {
        return Some((
            CandidateFormat::RawBinary,
            "Raw Linux Binary",
            90,
            format!("Standalone Linux binary ({name})"),
        ));
    }
    if ext.is_some_and(|e| e.eq_ignore_ascii_case("appimage")) {
        return Some((
            CandidateFormat::AppImage,
            "AppImage",
            84,
            format!("Portable AppImage ({name})"),
        ));
    }
    if ext.is_some_and(|e| e.eq_ignore_ascii_case("deb")) {
        return Some((
            CandidateFormat::Deb,
            "Debian Package (.deb)",
            76,
            format!("Debian package repacked for Arch ({name})"),
        ));
    }
    if ext.is_some_and(|e| e.eq_ignore_ascii_case("rpm")) && !low.ends_with(".src.rpm") {
        return Some((
            CandidateFormat::Rpm,
            "RPM Package (.rpm)",
            74,
            format!("RPM package repacked for Arch ({name})"),
        ));
    }
    None
}

fn is_source_like_tarball(name: &str, repo: &str, tag: &str, target_arch: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if ![".tar.gz", ".tgz", ".tar.xz", ".tar.zst", ".tar.bz2", ".zip"]
        .iter()
        .any(|ext| low.ends_with(ext))
    {
        return false;
    }
    if has_token(&low, LINUX_TOKENS) {
        return false;
    }
    let (_, matched) = arch_compatibility(&low, target_arch);
    if matched {
        return false;
    }
    let clean_tag = tag.trim_start_matches(['v', 'V']).to_ascii_lowercase();
    low.contains("source")
        || low.contains("src")
        || (low.contains(&repo.to_ascii_lowercase())
            && (!clean_tag.is_empty() && low.contains(&clean_tag)))
}

fn arch_compatibility(lower_name: &str, target_arch: &str) -> (bool, bool) {
    let (wanted, opposite): (&[&str], &[&str]) = if target_arch == "aarch64" {
        (
            &["aarch64", "arm64", "armv8"],
            &["x86_64", "amd64", "x64", "x86-64"],
        )
    } else {
        (
            &["x86_64", "amd64", "x64", "x86-64"],
            &["aarch64", "arm64", "armv8"],
        )
    };
    if has_token(lower_name, wanted) {
        (true, true)
    } else if has_token(lower_name, opposite) || has_token(lower_name, OTHER_ARCH_TOKENS) {
        (false, false)
    } else {
        (true, false)
    }
}

fn has_token(lower_name: &str, tokens: &[&str]) -> bool {
    let parts: BTreeSet<&str> = lower_name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    tokens.iter().any(|tok| {
        if tok.contains('-') || tok.contains('_') {
            lower_name.contains(tok)
        } else {
            parts.contains(tok)
        }
    })
}

fn checksum_for(asset_name: &str, checksums: &BTreeMap<String, String>) -> ChecksumTrust {
    checksums
        .get(asset_name)
        .map_or(ChecksumTrust::Unverified, |sha256| {
            ChecksumTrust::Verified {
                sha256: sha256.clone(),
            }
        })
}

fn parse_sha256_line(line: &str) -> Option<(String, &str)> {
    let mut parts = line.split_whitespace();
    let hash = parts.next()?;
    let fname = parts.next()?;
    if is_hex_sha256(hash) {
        Some((hash.to_ascii_lowercase(), fname))
    } else {
        None
    }
}

fn is_hex_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn format_slug(fmt: CandidateFormat) -> &'static str {
    match fmt {
        CandidateFormat::ArchPkg => "arch_pkg",
        CandidateFormat::BinArchive => "bin_archive",
        CandidateFormat::RawBinary => "raw_binary",
        CandidateFormat::AppImage => "appimage",
        CandidateFormat::Deb => "deb",
        CandidateFormat::Rpm => "rpm",
        CandidateFormat::SourceMeson => "source_meson",
        CandidateFormat::SourceCargo => "source_cargo",
        CandidateFormat::SourceGo => "source_go",
        CandidateFormat::SourceCmake => "source_cmake",
        CandidateFormat::SourceZig => "source_zig",
        CandidateFormat::SourcePython => "source_python",
        CandidateFormat::SourceNode => "source_node",
        CandidateFormat::SourceAutotools => "source_autotools",
        CandidateFormat::SourceMake => "source_make",
    }
}
