use std::fs;

use ghpkg_core::detector::{InstallCandidate, SourceKind};
use ghpkg_core::github::RepoInfo;
use ghpkg_core::metadata::ExtractedMetadata;
use ghpkg_core::pkgbuild::{
    PkgbuildInput, PkgbuildSyncState, detect_pkgbuild_state, generate_pkgbuild,
    replace_custom_pkgbuild_with_backup, sh_sq, unified_diff, write_pkgbuild_files,
};
use ghpkg_core::{CandidateFormat, ChecksumTrust, PackageOverrides, RepoId, TrackingMode};

use crate::temp_paths;

#[test]
fn generates_zero_python_pkgbuild_with_overrides_and_safe_quoting() {
    let id: RepoId = "acme/viewer".parse().expect("valid id");
    let repo_info = RepoInfo {
        id: id.clone(),
        description: "Fast 'quoted' viewer".to_owned(),
        default_branch: "main".to_owned(),
        license: Some("MIT".to_owned()),
        stars: 42,
        html_url: "https://github.com/acme/viewer".to_owned(),
    };
    let candidate = InstallCandidate {
        id: "appimage:viewer.AppImage".to_owned(),
        format: CandidateFormat::AppImage,
        label: "AppImage".to_owned(),
        source_kind: SourceKind::ReleaseAsset,
        asset_name: "viewer.AppImage".to_owned(),
        asset_url: "https://github.com/acme/viewer/releases/download/v1.0/viewer.AppImage"
            .to_owned(),
        checksum: ChecksumTrust::Verified {
            sha256: "b".repeat(64),
        },
        score: 90,
        reason: "test".to_owned(),
    };
    let overrides = PackageOverrides {
        extra_depends: vec!["hicolor-icon-theme".to_owned()],
        extra_makedepends: vec!["squashfs-tools".to_owned()],
        extra_build_flags: Vec::new(),
    };
    let pb = generate_pkgbuild(&PkgbuildInput {
        repo_info: &repo_info,
        candidate: &candidate,
        mode: TrackingMode::Release,
        version_str: "v1.2.3",
        commit_sha: None,
        existing_pkg: None,
        root_files: &[],
        extracted: &ExtractedMetadata::default(),
        overrides: &overrides,
    });

    assert!(!pb.contains("python3"));
    assert!(pb.contains("pkgname='viewer-ghpkg'"));
    assert!(pb.contains("pkgver='1.2.3'"));
    assert!(pb.contains("hicolor-icon-theme"));
    assert!(pb.contains("squashfs-tools"));
    assert_eq!(sh_sq("a'b"), "'a'\"'\"'b'");
}

#[test]
fn detects_custom_pkgbuild_edits_diffs_and_backs_up_on_replace() {
    let (root, paths) = temp_paths("pkgbuild-custom");
    let id: RepoId = "acme/viewer".parse().expect("valid id");
    let initial = "pkgname='viewer-ghpkg'\npkgver='1.0.0'\n";
    let sha = write_pkgbuild_files(&paths, &id, initial).expect("write initial");

    assert_eq!(
        detect_pkgbuild_state(&paths.pkgbuild_file(&id), Some(&sha)),
        PkgbuildSyncState::Clean
    );

    let custom = "pkgname='viewer-ghpkg'\npkgver='1.0.0'\n# custom tweak\n";
    fs::write(paths.pkgbuild_file(&id), custom).expect("simulate external edit");
    assert_eq!(
        detect_pkgbuild_state(&paths.pkgbuild_file(&id), Some(&sha)),
        PkgbuildSyncState::CustomModified
    );

    let diff = unified_diff(custom, "pkgname='viewer-ghpkg'\npkgver='1.1.0'\n");
    assert!(diff.contains("+# custom tweak") || diff.contains("-# custom tweak"));
    assert!(diff.contains("+pkgver='1.1.0'"));

    let _ = replace_custom_pkgbuild_with_backup(
        &paths,
        &id,
        "pkgname='viewer-ghpkg'\npkgver='1.1.0'\n",
    )
    .expect("replace with backup");
    assert_eq!(
        fs::read_to_string(paths.backup_pkgbuild_file(&id)).expect("read backup"),
        custom
    );

    let _ = fs::remove_dir_all(&root);
}
