//! Pure-shell Arch Linux `PKGBUILD` generator and SHA-256 custom-edit protection.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};
use similar::TextDiff;

use crate::config::write_atomic_bytes;
use crate::detector::{InstallCandidate, SourceKind, detect_node_pm, host_arch};
use crate::domain::{CandidateFormat, ChecksumTrust, PackageOverrides, RepoId, TrackingMode};
use crate::error::CoreError;
use crate::github::RepoInfo;
use crate::metadata::ExtractedMetadata;
use crate::pacman::ExistingPacmanPkg;
use crate::paths::AppPaths;

/// Input bundle passed to [`generate_pkgbuild`].
#[derive(Debug, Clone)]
pub struct PkgbuildInput<'a> {
    /// Upstream repository metadata.
    pub repo_info: &'a RepoInfo,
    /// Selected install candidate.
    pub candidate: &'a InstallCandidate,
    /// Active tracking mode.
    pub mode: TrackingMode,
    /// Raw upstream version tag or base version.
    pub version_str: &'a str,
    /// Optional latest commit SHA for `GitCommit` mode.
    pub commit_sha: Option<&'a str>,
    /// Existing local Arch package for dependency/conflict inheritance.
    pub existing_pkg: Option<&'a ExistingPacmanPkg>,
    /// Repository root filenames.
    pub root_files: &'a [String],
    /// Statically extracted manifest metadata.
    pub extracted: &'a ExtractedMetadata,
    /// Persistent per-package user overrides.
    pub overrides: &'a PackageOverrides,
}

/// Synchronization state of an on-disk `PKGBUILD` relative to its last generated hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PkgbuildSyncState {
    /// No `PKGBUILD` file exists yet.
    Missing,
    /// File matches the recorded `generated_pkgbuild_sha256` hash.
    Clean,
    /// File differs from the generated hash (or has no recorded hash) — protect as custom.
    CustomModified,
}

/// Wraps a string safely inside POSIX single quotes.
pub fn sh_sq(value: &str) -> String {
    let cleaned = value.replace(['\r', '\n', '\0'], " ");
    format!("'{}'", cleaned.replace('\'', "'\"'\"'"))
}

/// Computes lowercase hex SHA-256 of UTF-8 text.
pub fn sha256_hex(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Produces a sanitized Arch base package name from a repository name.
pub fn sanitize_base_name(repo_name: &str) -> String {
    let mut out = String::new();
    for ch in repo_name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '@' | '.' | '_' | '+' | '-') {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches(['-', '.']);
    if trimmed.is_empty() {
        "ghpkg".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Produces the `ghpkg`-managed Arch `pkgname` (`<base>-ghpkg` or `<base>-ghpkg-git`).
pub fn sanitize_pkgname(repo_name: &str, mode: TrackingMode) -> String {
    let base = sanitize_base_name(repo_name);
    let suffix = match mode {
        TrackingMode::Release => "-ghpkg",
        TrackingMode::GitCommit => "-ghpkg-git",
    };
    if base.ends_with(suffix) {
        base
    } else {
        format!("{base}{suffix}")
    }
}

/// Sanitizes an upstream tag or version string for Arch `pkgver`.
pub fn sanitize_pkgver(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .filter(|rest| rest.as_bytes().first().is_some_and(u8::is_ascii_digit))
        .unwrap_or(trimmed);

    let mut out = String::new();
    for ch in without_v.chars() {
        if matches!(ch, '-' | '/' | ':') {
            out.push('.');
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '_') {
            out.push(ch);
        }
    }
    let clean = out.trim_matches('.');
    if clean.is_empty() {
        fallback.to_owned()
    } else {
        clean.to_owned()
    }
}

/// Generates a complete, pure-shell (zero runtime Python) Arch Linux `PKGBUILD`.
pub fn generate_pkgbuild(input: &PkgbuildInput<'_>) -> String {
    let repo_id = &input.repo_info.id;
    let base_name = sanitize_base_name(repo_id.repo());
    let pkgname = sanitize_pkgname(repo_id.repo(), input.mode);
    let mut pkgver = sanitize_pkgver(input.version_str, "0.1.0");
    if input.mode == TrackingMode::GitCommit
        && let Some(sha) = input.commit_sha
    {
        let short: String = sha.chars().take(9).collect();
        if !short.is_empty() {
            pkgver = format!("{pkgver}.r0.g{short}");
        }
    }

    let fmt = input.candidate.format;
    let sha_sum = match &input.candidate.checksum {
        ChecksumTrust::Verified { sha256 } => sha256.as_str(),
        ChecksumTrust::Unverified => "SKIP",
    };

    let mut depends = Vec::new();
    let mut makedepends = Vec::new();
    let mut optdepends = Vec::new();
    if let Some(ex) = input.existing_pkg {
        extend_unique(&mut depends, &ex.depends);
        extend_unique(&mut optdepends, &ex.optdepends);
    }
    extend_unique(&mut depends, &input.extracted.confirmed_depends);
    extend_unique(&mut optdepends, &input.extracted.optdepends);
    extend_unique(&mut makedepends, &input.extracted.makedepends);

    let (source_entry, noextract_line, body) =
        build_recipe(input, &base_name, &mut depends, &mut makedepends);

    extend_unique(&mut depends, &input.overrides.extra_depends);
    extend_unique(&mut makedepends, &input.overrides.extra_makedepends);

    let (provides, conflicts) =
        build_provides_conflicts(&base_name, &pkgname, input.existing_pkg, input.extracted);
    let desc: String = if input.repo_info.description.is_empty() {
        format!("{} from GitHub", repo_id.repo())
    } else {
        input.repo_info.description.chars().take(200).collect()
    };
    let license = input.repo_info.license.as_deref().unwrap_or("custom");
    let options_line = if is_prebuilt_format(fmt) {
        "options=('!strip' '!debug' '!emptydirs')"
    } else {
        "options=('!debug')"
    };

    let mut out = String::new();
    let _ = writeln!(out, "# Generated by ghpkg");
    let _ = writeln!(out, "# Upstream: {}", input.repo_info.html_url);
    let _ = writeln!(out, "# Candidate: {}", input.candidate.id);
    let _ = writeln!(out);
    let _ = writeln!(out, "pkgname={}", sh_sq(&pkgname));
    let _ = writeln!(out, "_appname={}", sh_sq(&base_name));
    let _ = writeln!(out, "pkgver={}", sh_sq(&pkgver));
    let _ = writeln!(out, "pkgrel=1");
    let _ = writeln!(out, "pkgdesc={}", sh_sq(&desc));
    let _ = writeln!(out, "arch={}", arch_array(fmt));
    let _ = writeln!(out, "url={}", sh_sq(&input.repo_info.html_url));
    let _ = writeln!(out, "license=({})", sh_sq(license));
    let _ = writeln!(out, "{options_line}");
    let _ = writeln!(out, "depends={}", format_bash_array(&depends));
    let _ = writeln!(out, "makedepends={}", format_bash_array(&makedepends));
    if !optdepends.is_empty() {
        let _ = writeln!(out, "optdepends={}", format_bash_array(&optdepends));
    }
    let _ = writeln!(out, "provides={}", format_bash_array(&provides));
    let _ = writeln!(out, "conflicts={}", format_bash_array(&conflicts));
    if let Some(noextract) = noextract_line {
        let _ = writeln!(out, "{noextract}");
    }
    let _ = writeln!(out, "source=({})", sh_sq(&source_entry));
    let _ = writeln!(out, "sha256sums=({})", sh_sq(sha_sum));
    let _ = writeln!(out);
    let _ = writeln!(out, "{body}");
    out
}

/// Checks whether the on-disk `PKGBUILD` matches the last generated SHA-256 hash.
pub fn detect_pkgbuild_state(
    live_path: &Path,
    generated_sha256: Option<&str>,
) -> PkgbuildSyncState {
    let Ok(content) = fs::read_to_string(live_path) else {
        return PkgbuildSyncState::Missing;
    };
    let Some(expected) = generated_sha256 else {
        return PkgbuildSyncState::CustomModified;
    };
    if sha256_hex(&content) == expected {
        PkgbuildSyncState::Clean
    } else {
        PkgbuildSyncState::CustomModified
    }
}

/// Produces a unified diff between the current on-disk `PKGBUILD` and proposed content.
pub fn unified_diff(current: &str, proposed: &str) -> String {
    TextDiff::from_lines(current, proposed)
        .unified_diff()
        .context_radius(3)
        .header("PKGBUILD (custom)", "PKGBUILD.generated")
        .to_string()
}

/// Atomically writes both `PKGBUILD` and `PKGBUILD.generated` and returns the SHA-256 digest.
pub fn write_pkgbuild_files(
    paths: &AppPaths,
    id: &RepoId,
    content: &str,
) -> Result<String, CoreError> {
    let bytes = content.as_bytes();
    write_atomic_bytes(&paths.pkgbuild_file(id), bytes)?;
    write_atomic_bytes(&paths.generated_pkgbuild_file(id), bytes)?;
    Ok(sha256_hex(content))
}

/// Saves the existing `PKGBUILD` to `PKGBUILD.bak` before replacing it atomically.
pub fn replace_custom_pkgbuild_with_backup(
    paths: &AppPaths,
    id: &RepoId,
    new_content: &str,
) -> Result<String, CoreError> {
    let live = paths.pkgbuild_file(id);
    if live.exists() {
        let old = fs::read(&live).map_err(|source| CoreError::Io {
            path: live.clone(),
            source,
        })?;
        write_atomic_bytes(&paths.backup_pkgbuild_file(id), &old)?;
    }
    write_pkgbuild_files(paths, id, new_content)
}

fn build_recipe(
    input: &PkgbuildInput<'_>,
    base_name: &str,
    depends: &mut Vec<String>,
    makedepends: &mut Vec<String>,
) -> (String, Option<String>, String) {
    let asset_name = &input.candidate.asset_name;
    let asset_url = &input.candidate.asset_url;
    let fmt = input.candidate.format;

    if input.candidate.source_kind == SourceKind::Git {
        push_unique(makedepends, "git");
        let source_entry = format!("{base_name}::{asset_url}");
        let pkgver_fn = git_pkgver_fn();
        let build_body = build_source_recipe(input, makedepends);
        return (source_entry, None, format!("{pkgver_fn}\n\n{build_body}"));
    }

    let source_entry = format!("{asset_name}::{asset_url}");
    let noextract = Some(format!("noextract=({})", sh_sq(asset_name)));

    match fmt {
        CandidateFormat::ArchPkg => (source_entry, noextract, arch_pkg_recipe(asset_name)),
        CandidateFormat::Deb => (source_entry, noextract, deb_recipe(asset_name)),
        CandidateFormat::Rpm => (source_entry, noextract, rpm_recipe(asset_name)),
        CandidateFormat::AppImage => {
            push_unique(depends, "fuse2");
            push_unique(depends, "fuse3");
            (source_entry, noextract, appimage_recipe(asset_name))
        }
        CandidateFormat::RawBinary => {
            push_unique(depends, "glibc");
            (source_entry, noextract, raw_binary_recipe(asset_name))
        }
        CandidateFormat::BinArchive => (source_entry, None, bin_archive_recipe()),
        _ => (source_entry, None, build_source_recipe(input, makedepends)),
    }
}

fn build_source_recipe(input: &PkgbuildInput<'_>, makedepends: &mut Vec<String>) -> String {
    let extra = input
        .overrides
        .extra_build_flags
        .iter()
        .map(|f| sh_sq(f))
        .collect::<Vec<_>>()
        .join(" ");
    let extra_suffix = if extra.is_empty() {
        String::new()
    } else {
        format!(" {extra}")
    };

    match input.candidate.format {
        CandidateFormat::SourceMeson => {
            extend_unique(
                makedepends,
                &["meson".to_owned(), "ninja".to_owned(), "pkgconf".to_owned()],
            );
            let mut flags = vec!["-Db_ndebug=true".to_owned()];
            flags.extend(input.extracted.meson_flags.iter().cloned());
            if input.extracted.meson_has_build_revision {
                flags.push(format!(
                    "-Dbuild_revision={}",
                    sanitize_pkgver(input.version_str, "0.1.0")
                ));
            }
            let joined = flags.join(" ");
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  arch-meson \"$src\" \"${{srcdir}}/build-release\" {joined}{extra_suffix}\n  meson compile -C \"${{srcdir}}/build-release\"\n}}\n\npackage() {{\n  meson install -C \"${{srcdir}}/build-release\" --no-rebuild --destdir \"${{pkgdir}}\"\n}}",
                helper_find_srcdir("meson.build")
            )
        }
        CandidateFormat::SourceCargo => {
            push_unique(makedepends, "cargo");
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  export RUSTUP_TOOLCHAIN=stable\n  export CARGO_TARGET_DIR=\"${{srcdir}}/target\"\n  cargo build --release --locked{extra_suffix} || cargo build --release{extra_suffix}\n}}\n\npackage() {{\n  local target_dir=\"${{srcdir}}/target/release\"\n  while IFS= read -r -d '' bin; do\n    local bname\n    bname=$(basename \"$bin\")\n    [[ $bname == *.so* || $bname == *.d ]] && continue\n    if file -b \"$bin\" 2>/dev/null | grep -q 'ELF'; then\n      install -Dm755 \"$bin\" \"${{pkgdir}}/usr/bin/${{bname}}\"\n    fi\n  done < <(find \"$target_dir\" -maxdepth 1 -type f -executable -print0 2>/dev/null)\n}}",
                helper_find_srcdir("Cargo.toml")
            )
        }
        CandidateFormat::SourceGo => {
            push_unique(makedepends, "go");
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  export GOFLAGS=\"-buildmode=pie -trimpath -mod=readonly -modcacherw\"\n  mkdir -p \"${{srcdir}}/gobuild\"\n  if [[ -d ./cmd ]]; then\n    go build{extra_suffix} -o \"${{srcdir}}/gobuild/\" ./cmd/...\n  else\n    go build{extra_suffix} -o \"${{srcdir}}/gobuild/${{_appname}}\" .\n  fi\n}}\n\npackage() {{\n  while IFS= read -r -d '' bin; do\n    install -Dm755 \"$bin\" \"${{pkgdir}}/usr/bin/$(basename \"$bin\")\"\n  done < <(find \"${{srcdir}}/gobuild\" -maxdepth 1 -type f -executable -print0)\n}}",
                helper_find_srcdir("go.mod")
            )
        }
        CandidateFormat::SourceCmake => {
            extend_unique(makedepends, &["cmake".to_owned(), "ninja".to_owned()]);
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cmake -B \"${{srcdir}}/build-release\" -S \"$src\" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr -Wno-dev{extra_suffix}\n  cmake --build \"${{srcdir}}/build-release\"\n}}\n\npackage() {{\n  DESTDIR=\"${{pkgdir}}\" cmake --install \"${{srcdir}}/build-release\"\n}}",
                helper_find_srcdir("CMakeLists.txt")
            )
        }
        CandidateFormat::SourceZig => {
            push_unique(makedepends, "zig");
            format!(
                "{}\n\npackage() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  zig build -Doptimize=ReleaseSafe{extra_suffix} --prefix \"${{pkgdir}}/usr\"\n}}",
                helper_find_srcdir("build.zig")
            )
        }
        CandidateFormat::SourcePython => {
            extend_unique(
                makedepends,
                &[
                    "python-build".to_owned(),
                    "python-installer".to_owned(),
                    "python-wheel".to_owned(),
                ],
            );
            let marker = if input.root_files.iter().any(|f| f == "pyproject.toml") {
                "pyproject.toml"
            } else {
                "setup.py"
            };
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  python -m build --wheel --no-isolation{extra_suffix}\n}}\n\npackage() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  python -m installer --destdir=\"${{pkgdir}}\" dist/*.whl\n}}",
                helper_find_srcdir(marker)
            )
        }
        CandidateFormat::SourceNode => node_recipe(input, makedepends, &extra_suffix),
        CandidateFormat::SourceAutotools => {
            extend_unique(
                makedepends,
                &[
                    "autoconf".to_owned(),
                    "automake".to_owned(),
                    "make".to_owned(),
                ],
            );
            let marker = if input.root_files.iter().any(|f| f == "configure") {
                "configure"
            } else {
                "configure.ac"
            };
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  [[ ! -x ./configure && -f ./configure.ac ]] && autoreconf -fiv\n  ./configure --prefix=/usr{extra_suffix}\n  make\n}}\n\npackage() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  make DESTDIR=\"${{pkgdir}}\" install\n}}",
                helper_find_srcdir(marker)
            )
        }
        _ => {
            push_unique(makedepends, "make");
            format!(
                "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  make PREFIX=/usr{extra_suffix}\n}}\n\npackage() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  make PREFIX=/usr DESTDIR=\"${{pkgdir}}\" install\n}}",
                helper_find_srcdir("Makefile")
            )
        }
    }
}

fn node_recipe(
    input: &PkgbuildInput<'_>,
    makedepends: &mut Vec<String>,
    extra_suffix: &str,
) -> String {
    let pm = detect_node_pm(input.root_files);
    let (install_cmd, build_cmd, runner) = match pm {
        "bun" => {
            push_unique(makedepends, "bun");
            (
                "bun install --frozen-lockfile || bun install",
                "bun run build || true",
                "bun",
            )
        }
        "pnpm" => {
            extend_unique(makedepends, &["nodejs".to_owned(), "pnpm".to_owned()]);
            (
                "pnpm install --frozen-lockfile || pnpm install",
                "pnpm run build || true",
                "node",
            )
        }
        "yarn" => {
            extend_unique(makedepends, &["nodejs".to_owned(), "yarn".to_owned()]);
            (
                "yarn install --frozen-lockfile || yarn install",
                "yarn build || true",
                "node",
            )
        }
        _ => {
            extend_unique(makedepends, &["nodejs".to_owned(), "npm".to_owned()]);
            (
                "npm ci || npm install",
                "npm run build --if-present",
                "node",
            )
        }
    };

    let mut wrappers = String::new();
    for (bin_name, rel_target) in &input.extracted.node_bins {
        let _ = writeln!(
            wrappers,
            "  cat > \"${{pkgdir}}/usr/bin/{bin_name}\" <<WRAP\n#!/bin/sh\nexec {runner} \"/opt/${{_appname}}/{rel_target}\" \"\\$@\"\nWRAP\n  chmod 755 \"${{pkgdir}}/usr/bin/{bin_name}\""
        );
    }

    format!(
        "{}\n\nbuild() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  cd \"$src\" || return 1\n  {install_cmd}\n  {build_cmd}{extra_suffix}\n}}\n\npackage() {{\n  local src\n  src=$(_find_srcdir) || return 1\n  install -dm755 \"${{pkgdir}}/opt/${{_appname}}\"\n  cp -a \"${{src}}/.\" \"${{pkgdir}}/opt/${{_appname}}/\"\n  install -dm755 \"${{pkgdir}}/usr/bin\"\n{wrappers}}}",
        helper_find_srcdir("package.json")
    )
}

fn arch_pkg_recipe(asset_name: &str) -> String {
    format!(
        "package() {{\n  bsdtar -xpf \"${{srcdir}}/{asset_name}\" -C \"${{pkgdir}}\" \\\n    --exclude='.PKGINFO' --exclude='.BUILDINFO' --exclude='.MTREE' \\\n    --exclude='.INSTALL' --exclude='.CHANGELOG'\n}}"
    )
}

fn deb_recipe(asset_name: &str) -> String {
    format!(
        "{}\n\npackage() {{\n  local tmp=\"${{srcdir}}/_deb_extract\"\n  rm -rf \"$tmp\" && mkdir -p \"$tmp\"\n  bsdtar -xf \"${{srcdir}}/{asset_name}\" -C \"$tmp\"\n  local data_tar\n  data_tar=$(find \"$tmp\" -maxdepth 1 -name 'data.tar*' -print -quit)\n  [[ -n $data_tar ]] || return 1\n  bsdtar -xpf \"$data_tar\" -C \"${{pkgdir}}\"\n  _normalize_arch_fhs \"${{pkgdir}}\"\n}}",
        helper_normalize_fhs()
    )
}

fn rpm_recipe(asset_name: &str) -> String {
    format!(
        "{}\n\npackage() {{\n  bsdtar -xpf \"${{srcdir}}/{asset_name}\" -C \"${{pkgdir}}\"\n  _normalize_arch_fhs \"${{pkgdir}}\"\n}}",
        helper_normalize_fhs()
    )
}

fn appimage_recipe(asset_name: &str) -> String {
    format!(
        "package() {{\n  install -Dm755 \"${{srcdir}}/{asset_name}\" \"${{pkgdir}}/opt/${{_appname}}/${{_appname}}.AppImage\"\n  install -dm755 \"${{pkgdir}}/usr/bin\"\n  cat > \"${{pkgdir}}/usr/bin/${{_appname}}\" <<WRAP\n#!/bin/sh\n[ -e /dev/fuse ] || export APPIMAGE_EXTRACT_AND_RUN=1\nexec \"/opt/${{_appname}}/${{_appname}}.AppImage\" \"\\$@\"\nWRAP\n  chmod 755 \"${{pkgdir}}/usr/bin/${{_appname}}\"\n  local extract_dir=\"${{srcdir}}/_appimage_extract\"\n  rm -rf \"$extract_dir\" && mkdir -p \"$extract_dir\"\n  if command -v unsquashfs >/dev/null 2>&1; then\n    local sq_off\n    sq_off=$(LC_ALL=C grep -aob 'hsqs' \"${{srcdir}}/{asset_name}\" | head -n1 | cut -d: -f1 || true)\n    [[ -n $sq_off ]] && unsquashfs -no-progress -d \"$extract_dir/squashfs-root\" -o \"$sq_off\" \"${{srcdir}}/{asset_name}\" >/dev/null 2>&1 || true\n  fi\n  if [[ -d \"$extract_dir/squashfs-root\" ]]; then\n    local df\n    df=$(find \"$extract_dir/squashfs-root\" -maxdepth 4 -type f -name '*.desktop' -print -quit 2>/dev/null || true)\n    if [[ -n $df ]]; then\n      sed -E -e '/^TryExec=/d' -e \"s|^Exec=.*|Exec=/usr/bin/${{_appname}} %U|\" -e \"s|^Icon=.*|Icon=${{_appname}}|\" \"$df\" > \"${{srcdir}}/${{_appname}}.desktop\"\n      install -Dm644 \"${{srcdir}}/${{_appname}}.desktop\" \"${{pkgdir}}/usr/share/applications/${{_appname}}.desktop\"\n    fi\n  fi\n}}"
    )
}

fn raw_binary_recipe(asset_name: &str) -> String {
    format!(
        "package() {{\n  install -Dm755 \"${{srcdir}}/{asset_name}\" \"${{pkgdir}}/usr/bin/${{_appname}}\"\n}}"
    )
}

fn bin_archive_recipe() -> String {
    "package() {\n  local root=\"${srcdir}\"\n  local top_dirs\n  top_dirs=$(find \"${srcdir}\" -mindepth 1 -maxdepth 1 -type d ! -name '_*')\n  if [[ $(printf '%s\\n' \"$top_dirs\" | grep -c .) -eq 1 ]]; then\n    root=\"$top_dirs\"\n  fi\n  if [[ -d \"${root}/usr/bin\" ]]; then\n    cp -a \"${root}/usr\" \"${pkgdir}/usr\"\n    return 0\n  fi\n  local exe\n  if [[ -x \"${root}/${_appname}\" && ! -d \"${root}/${_appname}\" ]]; then\n    exe=\"${root}/${_appname}\"\n  elif [[ -x \"${root}/bin/${_appname}\" ]]; then\n    exe=\"${root}/bin/${_appname}\"\n  else\n    exe=$(find \"$root\" -maxdepth 3 -type f -executable ! -name '*.so*' ! -name '*.sh' -print -quit)\n  fi\n  [[ -n $exe ]] || return 1\n  install -Dm755 \"$exe\" \"${pkgdir}/usr/bin/${_appname}\"\n}".to_owned()
}

fn git_pkgver_fn() -> &'static str {
    "pkgver() {\n  cd \"${srcdir}/${_appname}\" || return 1\n  if git describe --long --tags >/dev/null 2>&1; then\n    git describe --long --tags --abbrev=9 | sed 's/^v//;s/\\([^-]*-g\\)/r\\1/;s/-/./g'\n  else\n    printf '0.1.0.r%s.g%s' \"$(git rev-list --count HEAD)\" \"$(git rev-parse --short=9 HEAD)\"\n  fi\n}"
}

fn helper_find_srcdir(marker: &str) -> String {
    format!(
        "_find_srcdir() {{\n  [[ -f \"${{srcdir}}/{marker}\" ]] && {{ printf '%s\\n' \"${{srcdir}}\"; return 0; }}\n  local found\n  found=$(find \"${{srcdir}}\" -maxdepth 2 -name {} -print -quit)\n  [[ -n $found ]] || return 1\n  dirname \"$found\"\n}}",
        sh_sq(marker)
    )
}

fn helper_normalize_fhs() -> &'static str {
    "_normalize_arch_fhs() {\n  local pkg=\"$1\"\n  for sdir in bin sbin usr/sbin; do\n    if [[ -d \"${pkg}/${sdir}\" && ! -L \"${pkg}/${sdir}\" ]]; then\n      mkdir -p \"${pkg}/usr/bin\" && cp -a \"${pkg}/${sdir}/.\" \"${pkg}/usr/bin/\" 2>/dev/null || true\n      rm -rf \"${pkg}/${sdir}\"\n    fi\n  done\n  for ldir in lib lib64 usr/lib64; do\n    if [[ -d \"${pkg}/${ldir}\" && ! -L \"${pkg}/${ldir}\" ]]; then\n      mkdir -p \"${pkg}/usr/lib\" && cp -a \"${pkg}/${ldir}/.\" \"${pkg}/usr/lib/\" 2>/dev/null || true\n      rm -rf \"${pkg}/${ldir}\"\n    fi\n  done\n}"
}

fn build_provides_conflicts(
    base_name: &str,
    pkgname: &str,
    existing: Option<&ExistingPacmanPkg>,
    extracted: &ExtractedMetadata,
) -> (Vec<String>, Vec<String>) {
    let mut provides = vec![base_name.to_owned()];
    let mut conflicts = vec![base_name.to_owned()];
    extend_unique(&mut provides, &extracted.provides);
    extend_unique(&mut conflicts, &extracted.conflicts);
    if let Some(ex) = existing
        && ex.name != pkgname
    {
        push_unique(&mut conflicts, &ex.name);
    }
    for alt in [
        format!("{base_name}-git"),
        format!("{base_name}-bin"),
        format!("{base_name}-ghpkg"),
        format!("{base_name}-ghpkg-git"),
    ] {
        if alt != pkgname {
            push_unique(&mut conflicts, &alt);
        }
    }
    (provides, conflicts)
}

fn is_prebuilt_format(fmt: CandidateFormat) -> bool {
    matches!(
        fmt,
        CandidateFormat::ArchPkg
            | CandidateFormat::BinArchive
            | CandidateFormat::RawBinary
            | CandidateFormat::AppImage
            | CandidateFormat::Deb
            | CandidateFormat::Rpm
    )
}

fn arch_array(fmt: CandidateFormat) -> String {
    if matches!(
        fmt,
        CandidateFormat::SourcePython | CandidateFormat::SourceNode
    ) {
        "('any')".to_owned()
    } else if !is_prebuilt_format(fmt) && host_arch() == "x86_64" {
        "('x86_64' 'aarch64')".to_owned()
    } else {
        format!("({})", sh_sq(host_arch()))
    }
}

fn format_bash_array(items: &[String]) -> String {
    if items.is_empty() {
        return "()".to_owned();
    }
    if items.len() == 1 {
        return format!("({})", sh_sq(&items[0]));
    }
    let mut out = String::from("(\n");
    for item in items {
        let _ = writeln!(out, "  {}", sh_sq(item));
    }
    out.push(')');
    out
}

fn push_unique(target: &mut Vec<String>, item: &str) {
    if !target.iter().any(|existing| existing == item) {
        target.push(item.to_owned());
    }
}

fn extend_unique(target: &mut Vec<String>, items: &[String]) {
    for item in items {
        push_unique(target, item);
    }
}
