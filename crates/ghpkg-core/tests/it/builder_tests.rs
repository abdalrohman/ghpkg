use std::fs;

use ghpkg_core::builder::{BuildPhase, parse_srcinfo_deps};
use ghpkg_core::helper_policy::{HelperAction, parse_and_validate};
use ghpkg_core::terminal::terminal_launch_args;

use crate::temp_paths;

#[test]
fn parses_srcinfo_deps_and_cancellability_rules() {
    let srcinfo = "\
pkgbase = demo-ghpkg
\tdepends = cairo
\tdepends = wayland
\tmakedepends = meson
\tmakedepends = ninja
\tcheckdepends = python-pytest
\tconflicts = demo
\tconflicts = demo-git
";
    let parsed = parse_srcinfo_deps(srcinfo);
    assert_eq!(
        parsed.all_required_deps(),
        vec!["cairo", "wayland", "meson", "ninja", "python-pytest"]
    );
    assert_eq!(parsed.conflicts, vec!["demo", "demo-git"]);

    assert!(BuildPhase::Queued.is_cancellable());
    assert!(BuildPhase::Building.is_cancellable());
    assert!(
        !BuildPhase::InstallingDeps {
            deps: vec!["cairo".to_owned()]
        }
        .is_cancellable()
    );
    assert!(
        !BuildPhase::InstallingPackage {
            artifacts: Vec::new()
        }
        .is_cancellable()
    );
}

#[test]
fn formats_terminal_launch_flags_per_emulator() {
    let cmd = vec!["makepkg".to_owned(), "-fC".to_owned()];
    assert_eq!(
        terminal_launch_args("ghostty", &cmd),
        vec!["-e", "makepkg", "-fC"]
    );
    assert_eq!(terminal_launch_args("kitty", &cmd), vec!["makepkg", "-fC"]);
    assert_eq!(terminal_launch_args("foot", &cmd), vec!["makepkg", "-fC"]);
    assert_eq!(
        terminal_launch_args("wezterm", &cmd),
        vec!["start", "--", "makepkg", "-fC"]
    );
    assert_eq!(
        terminal_launch_args("gnome-terminal", &cmd),
        vec!["--", "makepkg", "-fC"]
    );
}

#[test]
fn helper_policy_accepts_valid_ops_and_blocks_escapes_and_flags() {
    let deps_ok = parse_and_validate(&[
        "install-deps".to_owned(),
        "wayland".to_owned(),
        "libxkbcommon>=1.7".to_owned(),
    ])
    .expect("valid deps");
    assert!(matches!(deps_ok, HelperAction::InstallDeps(_)));

    assert!(
        parse_and_validate(&["install-deps".to_owned(), "--noconfirm".to_owned()]).is_err(),
        "flag injection rejected"
    );
    assert!(
        parse_and_validate(&["unknown".to_owned(), "foo".to_owned()]).is_err(),
        "unknown subcommand rejected"
    );
    assert!(
        parse_and_validate(&["remove-pkg".to_owned(), "-d".to_owned()]).is_err(),
        "flag rejected in remove-pkg"
    );

    let (root, _paths) = temp_paths("helper");
    let allowed = root.join("cache/ghpkg/pkgs");
    fs::create_dir_all(&allowed).expect("create pkgs dir");
    let good_pkg = allowed.join("demo-1.0.0-1-x86_64.pkg.tar.zst");
    fs::write(&good_pkg, b"stub").expect("write stub pkg");
    let bad_file = root.join("escape.pkg.tar.zst");
    fs::write(&bad_file, b"stub").expect("write escape pkg");

    let ok_install = parse_and_validate(&[
        "install-pkg".to_owned(),
        "--allowed-dir".to_owned(),
        allowed.to_string_lossy().into_owned(),
        good_pkg.to_string_lossy().into_owned(),
    ])
    .expect("valid pkg inside ghpkg/pkgs");
    assert!(matches!(ok_install, HelperAction::InstallPackages(_)));

    assert!(
        parse_and_validate(&[
            "install-pkg".to_owned(),
            "--allowed-dir".to_owned(),
            allowed.to_string_lossy().into_owned(),
            bad_file.to_string_lossy().into_owned(),
        ])
        .is_err(),
        "path escape rejected"
    );

    let _ = fs::remove_dir_all(&root);
}
