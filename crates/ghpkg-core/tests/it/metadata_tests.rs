use ghpkg_core::metadata::{
    extract_cargo_sys_hints, extract_cmake_hints, extract_meson_metadata,
    extract_package_json_bins, extract_pyproject_metadata, parse_deb_control, parse_pkginfo,
};

#[test]
fn parses_pkginfo_and_deb_control() {
    let pkginfo = "# comment\npkgname = demo\ndepend = cairo\ndepend = wayland\noptdepend = jq: json\nprovides = demo-bin\nconflict = demo-git\n";
    let meta = parse_pkginfo(pkginfo);
    assert_eq!(meta.confirmed_depends, vec!["cairo", "wayland"]);
    assert_eq!(meta.optdepends, vec!["jq: json"]);
    assert_eq!(meta.provides, vec!["demo-bin"]);
    assert_eq!(meta.conflicts, vec!["demo-git"]);

    let deb = "Package: demo\nDepends: libssl3 (>= 3.0), libgtk-3-0 | libgtk-4-0\n";
    let deb_meta = parse_deb_control(deb);
    assert_eq!(deb_meta.hinted_depends, vec!["openssl", "gtk3"]);
}

#[test]
fn extracts_source_manifest_metadata_without_hardcoded_apps() {
    let pyproject = r#"
[build-system]
requires = ["hatchling>=1.18"]
[project]
dependencies = ["requests>=2.31"]
"#;
    let py = extract_pyproject_metadata(pyproject);
    assert_eq!(py.makedepends, vec!["python-hatchling"]);
    assert_eq!(py.hinted_depends, vec!["python-requests"]);

    let pkg_json = r#"{"bin": {"mycli": "./dist/cli.js"}}"#;
    assert_eq!(
        extract_package_json_bins(pkg_json, "fallback"),
        vec![("mycli".to_owned(), "dist/cli.js".to_owned())]
    );

    let meson_build = "cairo = dependency('cairo')\nwl = dependency('wayland-client')\n";
    let meson_opts = "option('tests', type: 'feature')\noption('build_revision', type: 'string')\n";
    let meson = extract_meson_metadata(Some(meson_build), Some(meson_opts));
    assert_eq!(meson.hinted_depends, vec!["cairo", "wayland"]);
    assert_eq!(meson.meson_flags, vec!["-Dtests=disabled"]);
    assert!(meson.meson_has_build_revision);

    let cargo =
        "[dependencies]\nopenssl-sys = \"0.9\"\n[build-dependencies]\nwayland-sys = \"0.31\"\n";
    assert_eq!(
        extract_cargo_sys_hints(cargo).hinted_depends,
        vec!["openssl", "wayland"]
    );

    let cmake = "find_package(Cairo REQUIRED)\nfind_package(ZLIB)\n";
    assert_eq!(
        extract_cmake_hints(cmake).hinted_depends,
        vec!["cairo", "zlib"]
    );
}
