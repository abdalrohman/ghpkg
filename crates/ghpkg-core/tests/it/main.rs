mod builder_tests;
mod detector_tests;
mod metadata_tests;
mod pacman_tests;
mod pkgbuild_tests;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ghpkg_core::{
    AppConfig, AppPaths, CandidateFormat, ChecksumTrust, PackageOverrides, REGISTRY_SCHEMA_VERSION,
    RegistryStore, RepoId, ThemeMode, TrackedPackage, TrackingMode,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn temp_paths(label: &str) -> (PathBuf, AppPaths) {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root =
        std::env::temp_dir().join(format!("ghpkg-core-{label}-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let paths = AppPaths::from_roots(root.join("config"), root.join("data"), root.join("cache"));
    (root, paths)
}

#[allow(clippy::expect_used, reason = "integration test fixture helper")]
pub(crate) fn sample_package(id: &str) -> TrackedPackage {
    let repo_id: RepoId = id.parse().expect("valid sample repo id");
    TrackedPackage {
        owner: repo_id.owner().to_owned(),
        repo: repo_id.repo().to_owned(),
        url: format!("https://github.com/{repo_id}"),
        description: "Sample tracked package".to_owned(),
        license: Some("MIT".to_owned()),
        branch: "main".to_owned(),
        pkgname: format!("{}-ghpkg", repo_id.repo()),
        installed_pkgname: None,
        installed_version: None,
        installed_commit: None,
        mode: TrackingMode::Release,
        include_prereleases: false,
        asset_pattern: None,
        format: CandidateFormat::BinArchive,
        candidate_id: "bin_archive:sample".to_owned(),
        asset_name: Some("sample.tar.zst".to_owned()),
        asset_url: format!("https://github.com/{repo_id}/releases/download/v1.0.0/sample.tar.zst"),
        checksum: ChecksumTrust::Verified {
            sha256: "deadbeef".to_owned(),
        },
        latest_version: Some("1.0.0".to_owned()),
        latest_tag: Some("v1.0.0".to_owned()),
        latest_commit: None,
        release_etag: None,
        commit_etag: None,
        update_available: false,
        generated_pkgbuild_sha256: None,
        last_notified_version: None,
        last_checked: None,
        overrides: PackageOverrides::default(),
        id: repo_id,
    }
}

#[test]
fn repo_id_parses_shorthand_and_https_urls() {
    let shorthand: RepoId = "sharkdp/bat".parse().expect("shorthand parses");
    assert_eq!(shorthand.as_str(), "sharkdp/bat");
    assert_eq!(shorthand.slug(), "sharkdp__bat");

    let url: RepoId = "https://github.com/zed-industries/gpui.git"
        .parse()
        .expect("https url parses");
    assert_eq!(url.owner(), "zed-industries");
    assert_eq!(url.repo(), "gpui");

    assert!("http://github.com/a/b".parse::<RepoId>().is_err());
    assert!("https://gitlab.com/a/b".parse::<RepoId>().is_err());
    assert!("../etc/passwd".parse::<RepoId>().is_err());
    assert!("owner/repo with space".parse::<RepoId>().is_err());
}

#[test]
fn config_round_trips_via_atomic_toml_write() {
    let (root, paths) = temp_paths("config");
    let cfg = AppConfig {
        theme: ThemeMode::Dark,
        close_to_tray: false,
        auto_check_interval_minutes: 60,
        notify_on_update: true,
        aur_collision_check: false,
        max_concurrent_checks: 4,
        editor: Some("nvim".to_owned()),
        terminal: Some("ghostty".to_owned()),
    };

    cfg.save_atomic(&paths.config_file())
        .expect("save config succeeds");
    let loaded = AppConfig::load_or_default(&paths.config_file()).expect("load config succeeds");
    assert_eq!(loaded, cfg);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn registry_store_persists_upserts_and_removes_atomically() {
    let (root, paths) = temp_paths("registry");
    let store = RegistryStore::new(paths.clone());

    let empty = store.load().expect("missing registry returns default");
    assert_eq!(empty.schema_version, REGISTRY_SCHEMA_VERSION);
    assert_eq!(empty.packages, []);

    let pkg = sample_package("jdx/mise");
    store
        .mutate(|reg| {
            reg.upsert(pkg.clone());
            reg.last_check = Some("2026-12-30T20:00:00Z".to_owned());
        })
        .expect("mutate succeeds");

    let loaded = store.load().expect("reload succeeds");
    assert_eq!(loaded.packages.len(), 1);
    assert_eq!(loaded.find(&pkg.id), Some(&pkg));

    let removed = store
        .mutate(|reg| reg.remove(&pkg.id))
        .expect("remove succeeds");
    assert!(removed);
    assert_eq!(store.load().expect("reload after remove").packages, []);

    let _ = fs::remove_dir_all(&root);
}
