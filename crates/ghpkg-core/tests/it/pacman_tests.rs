use std::cmp::Ordering;

use ghpkg_core::pacman::{parse_pacman_qi_blocks, parse_pacman_si_summary, pure_vercmp};

#[test]
fn parses_pacman_qi_and_si_outputs() {
    let qi = "Name            : bat\nVersion         : 0.25.0-1\nDepends On      : gcc-libs  libgit2\n\nName            : fd\nVersion         : 10.2.0-1\n";
    let blocks = parse_pacman_qi_blocks(qi);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].get("Name").map(String::as_str), Some("bat"));
    assert_eq!(
        blocks[1].get("Version").map(String::as_str),
        Some("10.2.0-1")
    );

    let si = "Repository      : extra\nName            : bat\nVersion         : 0.25.0-1\n";
    let match_info = parse_pacman_si_summary(si).expect("parse si");
    assert_eq!(match_info.repository, "extra");
    assert_eq!(match_info.name, "bat");
}

#[test]
fn pure_vercmp_orders_semver_like_versions() {
    assert_eq!(pure_vercmp("1.2.0", "1.10.0"), Ordering::Less);
    assert_eq!(pure_vercmp("2.0.0", "2.0.0"), Ordering::Equal);
    assert_eq!(pure_vercmp("1.2.3", "1.2.3rc1"), Ordering::Less);
}
