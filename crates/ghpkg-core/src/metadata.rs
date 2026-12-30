//! Non-executing static metadata and dependency extraction from upstream manifests.
//!
//! Replaces hardcoded per-application overrides with general extraction across Arch
//! `.PKGINFO`, Debian `control`, `meson.build` / `meson_options.txt`, `pyproject.toml`,
//! `package.json`, `Cargo.toml`, and `CMakeLists.txt`.

use std::collections::BTreeSet;

/// Structured dependency and build metadata extracted statically without executing code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtractedMetadata {
    /// High-confidence Arch package names (e.g. from `.PKGINFO` or `pyproject.toml`).
    pub confirmed_depends: Vec<String>,
    /// Unverified pkg-config / library / crate hints to resolve against Arch repos.
    pub hinted_depends: Vec<String>,
    /// High-confidence build-time dependencies (`makedepends`).
    pub makedepends: Vec<String>,
    /// Optional dependencies.
    pub optdepends: Vec<String>,
    /// Virtual provisions.
    pub provides: Vec<String>,
    /// Conflicting packages.
    pub conflicts: Vec<String>,
    /// Safe Meson disable flags inferred from `meson_options.txt`.
    pub meson_flags: Vec<String>,
    /// Whether `meson_options.txt` defines a `build_revision` option.
    pub meson_has_build_revision: bool,
    /// Executable `(bin_name, relative_target)` entries parsed from `package.json`.
    pub node_bins: Vec<(String, String)>,
}

/// Parses an Arch `.PKGINFO` file into high-confidence [`ExtractedMetadata`].
pub fn parse_pkginfo(content: &str) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let value = val.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "depend" => push_unique(&mut meta.confirmed_depends, value),
            "optdepend" => push_unique(&mut meta.optdepends, value),
            "provides" => push_unique(&mut meta.provides, value),
            "conflict" => push_unique(&mut meta.conflicts, value),
            _ => {}
        }
    }
    meta
}

/// Parses a Debian `control` stanza into dependency hints.
pub fn parse_deb_control(content: &str) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();
    let mut current_field: Option<String> = None;
    let mut dep_buf = String::new();

    for line in content.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if matches!(
                current_field.as_deref(),
                Some("Depends" | "Pre-Depends" | "Recommends")
            ) {
                dep_buf.push(' ');
                dep_buf.push_str(line.trim());
            }
            continue;
        }
        if let Some((key, val)) = line.split_once(':') {
            let key_clean = key.trim();
            if matches!(key_clean, "Depends" | "Pre-Depends" | "Recommends") {
                dep_buf.push(',');
                dep_buf.push_str(val.trim());
            }
            current_field = Some(key_clean.to_owned());
        }
    }

    for entry in dep_buf.split(',') {
        let first_alt = entry.split('|').next().unwrap_or("").trim();
        let pkg = first_alt
            .split(['(', ' '])
            .next()
            .unwrap_or("")
            .trim()
            .split(':')
            .next()
            .unwrap_or("");
        if !pkg.is_empty() {
            let mapped = map_pc_name_to_arch_pkg(pkg).unwrap_or(pkg);
            push_unique(&mut meta.hinted_depends, mapped);
        }
    }
    meta
}

/// Extracts Python build backend dependencies from `pyproject.toml`.
pub fn extract_pyproject_metadata(content: &str) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();
    let Ok(doc) = toml::from_str::<toml::Value>(content) else {
        return meta;
    };

    if let Some(requires) = doc
        .get("build-system")
        .and_then(|v| v.get("requires"))
        .and_then(toml::Value::as_array)
    {
        for req in requires.iter().filter_map(toml::Value::as_str) {
            let norm = normalize_python_dep(req);
            if let Some(arch_pkg) = map_python_build_dep(&norm) {
                push_unique(&mut meta.makedepends, arch_pkg);
            }
        }
    }

    if let Some(deps) = doc
        .get("project")
        .and_then(|v| v.get("dependencies"))
        .and_then(toml::Value::as_array)
    {
        for dep in deps.iter().filter_map(toml::Value::as_str) {
            let norm = normalize_python_dep(dep);
            if !norm.is_empty() {
                push_unique(&mut meta.hinted_depends, &format!("python-{norm}"));
            }
        }
    }
    meta
}

/// Extracts `(command_name, relative_script_path)` entries from `package.json`.
pub fn extract_package_json_bins(content: &str, app_name: &str) -> Vec<(String, String)> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(content) else {
        return Vec::new();
    };
    let Some(bin_field) = json.get("bin") else {
        return Vec::new();
    };
    match bin_field {
        serde_json::Value::String(rel) => {
            let clean = rel.trim().trim_start_matches("./");
            if clean.is_empty() {
                Vec::new()
            } else {
                vec![(app_name.to_owned(), clean.to_owned())]
            }
        }
        serde_json::Value::Object(map) => {
            let mut out = Vec::new();
            for (name, val) in map {
                if let Some(rel) = val.as_str() {
                    let clean_name = name.rsplit('/').next().unwrap_or(name).trim();
                    let clean_rel = rel.trim().trim_start_matches("./");
                    if !clean_name.is_empty() && !clean_rel.is_empty() {
                        out.push((clean_name.to_owned(), clean_rel.to_owned()));
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Statically scans `meson.build` and `meson_options.txt` for dependencies and safe flags.
pub fn extract_meson_metadata(
    meson_build: Option<&str>,
    meson_options: Option<&str>,
) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();

    if let Some(build_text) = meson_build {
        for dep_name in extract_quoted_call_args(build_text, "dependency(") {
            if let Some(arch_pkg) = map_pc_name_to_arch_pkg(&dep_name) {
                push_unique(&mut meta.hinted_depends, arch_pkg);
            } else {
                push_unique(&mut meta.hinted_depends, &dep_name);
            }
        }
    }

    if let Some(opt_text) = meson_options {
        for opt_name in extract_quoted_call_args(opt_text, "option(") {
            match opt_name.as_str() {
                "tests" => push_unique(&mut meta.meson_flags, "-Dtests=disabled"),
                "benchmarks" => push_unique(&mut meta.meson_flags, "-Dbenchmarks=false"),
                "native_optimizations" => {
                    push_unique(&mut meta.meson_flags, "-Dnative_optimizations=false");
                }
                "build_revision" => meta.meson_has_build_revision = true,
                _ => {}
            }
        }
    }

    meta
}

/// Scans `Cargo.toml` for well-known `-sys` crates that require Arch system libraries.
pub fn extract_cargo_sys_hints(content: &str) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();
    let Ok(doc) = toml::from_str::<toml::Value>(content) else {
        return meta;
    };

    for section in ["dependencies", "build-dependencies"] {
        let Some(table) = doc.get(section).and_then(toml::Value::as_table) else {
            continue;
        };
        for crate_name in table.keys() {
            let hint = match crate_name.as_str() {
                "openssl-sys" => Some("openssl"),
                "gtk4" | "gtk4-sys" => Some("gtk4"),
                "libadwaita" | "libadwaita-sys" => Some("libadwaita"),
                "wayland-sys" => Some("wayland"),
                "xkbcommon-sys" => Some("libxkbcommon"),
                "dbus" | "libdbus-sys" => Some("dbus"),
                "libsqlite3-sys" => Some("sqlite"),
                "libgit2-sys" => Some("libgit2"),
                "onig_sys" => Some("oniguruma"),
                "alsa-sys" => Some("alsa-lib"),
                "curl-sys" => Some("curl"),
                _ => None,
            };
            if let Some(pkg) = hint {
                push_unique(&mut meta.hinted_depends, pkg);
            }
        }
    }
    meta
}

/// Scans `CMakeLists.txt` for `find_package(...)` and `pkg_check_modules(...)` hints.
pub fn extract_cmake_hints(content: &str) -> ExtractedMetadata {
    let mut meta = ExtractedMetadata::default();
    let mut seen = BTreeSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find("find_package(") {
            let rest = &trimmed[pos + "find_package(".len()..];
            if let Some(name) = rest
                .split([' ', ')', '\t'])
                .find(|tok| !tok.is_empty())
                .map(str::trim)
            {
                let key = name.to_ascii_lowercase();
                if seen.insert(key.clone())
                    && let Some(arch) = map_pc_name_to_arch_pkg(&key)
                {
                    push_unique(&mut meta.hinted_depends, arch);
                }
            }
        }
    }
    meta
}

/// Curated fallback table mapping common pkg-config / `CMake` / Debian names to Arch packages.
pub fn map_pc_name_to_arch_pkg(name: &str) -> Option<&'static str> {
    let key = name.trim().to_ascii_lowercase();
    match key.as_str() {
        "cairo" => Some("cairo"),
        "libcurl" | "curl" => Some("curl"),
        "fontconfig" => Some("fontconfig"),
        "freetype2" | "freetype" => Some("freetype2"),
        "gdk-pixbuf-2.0" => Some("gdk-pixbuf2"),
        "glib-2.0" | "gio-2.0" | "gobject-2.0" => Some("glib2"),
        "gtk4" | "gtk4-wayland" => Some("gtk4"),
        "gtk+-3.0" | "libgtk-3-0" => Some("gtk3"),
        "harfbuzz" => Some("harfbuzz"),
        "libarchive" => Some("libarchive"),
        "libpng" => Some("libpng"),
        "librsvg-2.0" => Some("librsvg"),
        "xkbcommon" | "libxkbcommon" => Some("libxkbcommon"),
        "libxml-2.0" => Some("libxml2"),
        "nlohmann_json" | "nlohmann-json" => Some("nlohmann-json"),
        "openssl" | "libssl" | "libssl3" => Some("openssl"),
        "pango" | "pangocairo" => Some("pango"),
        "sqlite3" => Some("sqlite"),
        "tomlplusplus" => Some("tomlplusplus"),
        "wayland-client" | "wayland-cursor" | "wayland-egl" => Some("wayland"),
        "wayland-protocols" => Some("wayland-protocols"),
        "liblzma" | "xz" => Some("xz"),
        "zlib" => Some("zlib"),
        "libzstd" | "zstd" => Some("zstd"),
        _ => None,
    }
}

fn map_python_build_dep(normalized: &str) -> Option<&'static str> {
    match normalized {
        "setuptools" => Some("python-setuptools"),
        "hatchling" => Some("python-hatchling"),
        "flit-core" => Some("python-flit-core"),
        "poetry-core" => Some("python-poetry-core"),
        "maturin" => Some("python-maturin"),
        "scikit-build-core" => Some("python-scikit-build-core"),
        "wheel" => Some("python-wheel"),
        _ => None,
    }
}

fn normalize_python_dep(raw: &str) -> String {
    raw.split(['>', '<', '=', '!', '~', ';', '[', ' '])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
}

fn extract_quoted_call_args(source: &str, needle: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut remaining = source;
    while let Some(pos) = remaining.find(needle) {
        let after = remaining[pos + needle.len()..].trim_start();
        let quote = after.chars().next();
        if matches!(quote, Some('\'' | '"'))
            && let Some(q) = quote
            && let Some(end) = after[1..].find(q)
        {
            let value = after[1..=end].trim();
            if !value.is_empty() {
                results.push(value.to_owned());
            }
            remaining = &after[1 + end..];
            continue;
        }
        remaining = after;
    }
    results
}

fn push_unique(target: &mut Vec<String>, item: &str) {
    if !target.iter().any(|existing| existing == item) {
        target.push(item.to_owned());
    }
}
