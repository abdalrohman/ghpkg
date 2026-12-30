use std::collections::BTreeMap;

use ghpkg_core::detector::{
    DetectionInput, detect_candidates, glob_matches, is_checksum_asset, parse_checksums,
};
use ghpkg_core::github::{CommitInfo, ReleaseAsset, ReleaseInfo, RepoInfo};
use ghpkg_core::{CandidateFormat, ChecksumTrust, RepoId, TrackingMode};

#[allow(clippy::expect_used, reason = "test fixture")]
fn repo_info() -> RepoInfo {
    let id: RepoId = "acme/tool".parse().expect("valid id");
    RepoInfo {
        id,
        description: "Test tool".to_owned(),
        default_branch: "main".to_owned(),
        license: Some("MIT".to_owned()),
        stars: 100,
        html_url: "https://github.com/acme/tool".to_owned(),
    }
}

fn asset(name: &str) -> ReleaseAsset {
    ReleaseAsset {
        name: name.to_owned(),
        size: 1024,
        download_url: format!("https://github.com/acme/tool/releases/download/v1.0.0/{name}"),
    }
}

#[test]
fn candidate_ranking_follows_format_priority_order() {
    let repo = repo_info();
    let release = ReleaseInfo {
        tag_name: "v1.0.0".to_owned(),
        name: "v1.0.0".to_owned(),
        published_at: "2026-12-01T00:00:00Z".to_owned(),
        body: String::new(),
        prerelease: false,
        is_tag_fallback: false,
        assets: vec![
            asset("tool-1.0.0-x86_64.rpm"),
            asset("tool-1.0.0-amd64.deb"),
            asset("tool-1.0.0-x86_64.AppImage"),
            asset("tool-linux-x86_64"),
            asset("tool-v1.0.0-x86_64-unknown-linux-gnu.tar.gz"),
            asset("tool-1.0.0-1-x86_64.pkg.tar.zst"),
            asset("tool-windows-x86_64.zip"),
            asset("tool-darwin-arm64.tar.gz"),
        ],
    };
    let commit = CommitInfo {
        sha: "abcdef1234567890".to_owned(),
        short_sha: "abcdef123".to_owned(),
        date: "2026-12-01T00:00:00Z".to_owned(),
        message: "init".to_owned(),
        branch: "main".to_owned(),
    };
    let root_files = vec!["Cargo.toml".to_owned()];
    let checksums = BTreeMap::new();

    let ranked = detect_candidates(&DetectionInput {
        repo_info: &repo,
        release: Some(&release),
        commit: Some(&commit),
        root_files: &root_files,
        checksums: &checksums,
        mode: Some(TrackingMode::Release),
        asset_pattern: None,
    });

    let summary: Vec<(CandidateFormat, ghpkg_core::SourceKind)> =
        ranked.iter().map(|c| (c.format, c.source_kind)).collect();
    assert_eq!(
        summary,
        vec![
            (
                CandidateFormat::ArchPkg,
                ghpkg_core::SourceKind::ReleaseAsset
            ),
            (
                CandidateFormat::BinArchive,
                ghpkg_core::SourceKind::ReleaseAsset
            ),
            (
                CandidateFormat::RawBinary,
                ghpkg_core::SourceKind::ReleaseAsset
            ),
            (
                CandidateFormat::AppImage,
                ghpkg_core::SourceKind::ReleaseAsset
            ),
            (CandidateFormat::Deb, ghpkg_core::SourceKind::ReleaseAsset),
            (CandidateFormat::Rpm, ghpkg_core::SourceKind::ReleaseAsset),
            (
                CandidateFormat::SourceCargo,
                ghpkg_core::SourceKind::ReleaseSource
            ),
            (CandidateFormat::SourceCargo, ghpkg_core::SourceKind::Git),
        ]
    );
}

#[test]
fn checksum_parser_and_asset_pattern_boost_selected_variant() {
    let assets = vec![
        asset("tool-x86_64-linux-musl.tar.gz"),
        asset("tool-x86_64-linux-gnu.tar.gz"),
        asset("SHA256SUMS"),
    ];
    assert!(is_checksum_asset("SHA256SUMS"));
    assert!(is_checksum_asset("tool.tar.gz.sha256"));
    let digest = "a".repeat(64);
    let parsed = parse_checksums(
        &assets,
        &[(
            "SHA256SUMS".to_owned(),
            format!("{digest}  tool-x86_64-linux-musl.tar.gz\n"),
        )],
    );
    assert_eq!(
        parsed
            .get("tool-x86_64-linux-musl.tar.gz")
            .map(String::as_str),
        Some(digest.as_str())
    );
    assert!(glob_matches(
        "*musl.tar.gz",
        "tool-x86_64-linux-musl.tar.gz"
    ));

    let repo = repo_info();
    let release = ReleaseInfo {
        tag_name: "v1.0.0".to_owned(),
        name: "v1.0.0".to_owned(),
        published_at: String::new(),
        body: String::new(),
        prerelease: false,
        is_tag_fallback: false,
        assets,
    };
    let ranked = detect_candidates(&DetectionInput {
        repo_info: &repo,
        release: Some(&release),
        commit: None,
        root_files: &[],
        checksums: &parsed,
        mode: Some(TrackingMode::Release),
        asset_pattern: Some("*musl.tar.gz"),
    });
    assert_eq!(ranked[0].asset_name, "tool-x86_64-linux-musl.tar.gz");
    assert!(matches!(ranked[0].checksum, ChecksumTrust::Verified { .. }));
}
