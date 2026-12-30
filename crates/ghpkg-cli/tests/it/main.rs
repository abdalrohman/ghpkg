use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

#[test]
fn cli_paths_list_help_and_helper_security_guards() {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("ghpkg-cli-it-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let bin = env!("CARGO_BIN_EXE_ghpkg");
    let paths_out = Command::new(bin)
        .arg("paths")
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .output()
        .expect("run ghpkg paths");
    assert!(paths_out.status.success());
    assert!(
        String::from_utf8_lossy(&paths_out.stdout).contains("app_id: io.github.abdalrohman.ghpkg")
    );

    let list_out = Command::new(bin)
        .args(["list", "--json"])
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .output()
        .expect("run ghpkg list --json");
    assert!(list_out.status.success());
    assert!(String::from_utf8_lossy(&list_out.stdout).contains("\"schema_version\": 1"));

    let help_out = Command::new(bin)
        .arg("--help")
        .output()
        .expect("run ghpkg --help");
    let help = String::from_utf8_lossy(&help_out.stdout);
    for cmd in [
        "install",
        "update",
        "update-all",
        "edit",
        "tray",
        "open",
        "completions",
        "manpage",
    ] {
        assert!(help.contains(cmd), "missing command {cmd} in --help");
    }

    let comp_out = Command::new(bin)
        .args(["completions", "bash"])
        .output()
        .expect("run ghpkg completions bash");
    assert!(comp_out.status.success());
    assert!(
        String::from_utf8_lossy(&comp_out.stdout).contains("_ghpkg"),
        "bash completion output should define _ghpkg"
    );

    let man_out = Command::new(bin)
        .arg("manpage")
        .output()
        .expect("run ghpkg manpage");
    assert!(man_out.status.success());
    assert!(
        String::from_utf8_lossy(&man_out.stdout).contains(".TH ghpkg"),
        "manpage output should contain .TH ghpkg header"
    );

    let helper = env!("CARGO_BIN_EXE_ghpkg-pacman-helper");
    let denied = Command::new(helper)
        .args(["install-deps", "--root=/tmp"])
        .output()
        .expect("run helper with injected flag");
    assert!(
        !denied.status.success(),
        "helper must reject injected flags"
    );

    let _ = fs::remove_dir_all(&root);
}
