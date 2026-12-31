//! Mission Control Bento v2 3-row Overview bento cards for the right Inspector pane.

use ghpkg_core::{ChecksumTrust, PkgbuildSyncState, TrackedPackage};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::assets::ui_icon;
use crate::state::InspectorTab;
use crate::theme::WorkbenchPalette;
use crate::views::format::{
    checksum_label, format_badge, format_icon, launch_update_in_terminal, mode_label, open_path,
    short_checksum_digest, short_timestamp,
};
use crate::views::inspector::badge_pill;
use crate::workbench::GhpkgWorkbench;

/// Renders the balanced 3-row bento Overview grid for `pkg`.
pub(super) fn render_overview(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(render_version_card(&wb.palette, pkg))
                .child(render_source_card(&wb.palette, pkg)),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(render_trust_card(
                    &wb.palette,
                    pkg,
                    wb.pkgbuild_view.sync_state,
                ))
                .child(render_quick_actions_card(wb, pkg)),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(render_highlights_card(wb, pkg, cx))
                .child(render_readiness_card(&wb.palette, pkg)),
        )
}

fn render_version_card(p: &WorkbenchPalette, pkg: &TrackedPackage) -> gpui_kit::Div {
    let installed = pkg.installed_version.as_deref().unwrap_or("Not installed");
    let latest = pkg.latest_version.as_deref().unwrap_or("Unknown");
    let status_pill = if pkg.update_available {
        badge_pill(
            p.accent_soft,
            p.accent_ink,
            IconName::ArrowUpRight,
            "Update Ready",
        )
    } else if pkg.installed_version.is_some() {
        badge_pill(
            p.success_soft,
            p.success,
            IconName::CircleCheck,
            "Up to date",
        )
    } else {
        badge_pill(
            p.bg_input,
            p.text_secondary,
            IconName::Package,
            "Not installed",
        )
    };

    bento_card(p)
        .child(card_header(p, "Version Delta", status_pill))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_base()
                .font_bold()
                .child(div().text_color(p.text_primary).child(installed.to_owned()))
                .when(pkg.update_available, |el| {
                    el.child(ui_icon(IconName::ArrowRight, 14.0, p.text_muted))
                        .child(div().text_color(p.accent).child(latest.to_owned()))
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child(format!("Arch package: {}", pkg.pkgname)),
        )
}

fn render_source_card(p: &WorkbenchPalette, pkg: &TrackedPackage) -> gpui_kit::Div {
    let chip = div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(p.bg_input)
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_xs()
        .text_color(p.text_secondary)
        .child(ui_icon(format_icon(pkg.format), 12.0, p.text_muted))
        .child(format_badge(pkg.format));

    bento_card(p)
        .child(card_header(p, "Source & Install Candidate", chip))
        .child(
            div()
                .text_xs()
                .font_medium()
                .text_color(p.text_primary)
                .truncate()
                .child(
                    pkg.asset_name
                        .as_deref()
                        .unwrap_or("Source archive / git")
                        .to_owned(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(p.text_muted)
                .child(format!("Branch: {}", pkg.branch))
                .child(format!(
                    "Last checked: {}",
                    short_timestamp(pkg.last_checked.as_deref())
                )),
        )
}

fn render_trust_card(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    sync: PkgbuildSyncState,
) -> gpui_kit::Div {
    let verified = matches!(pkg.checksum, ChecksumTrust::Verified { .. });
    let (bg, fg, icon) = if verified {
        (p.success_soft, p.success, IconName::ShieldCheck)
    } else {
        (p.warning_soft, p.warning, IconName::ShieldAlert)
    };
    let digest = short_checksum_digest(&pkg.checksum).map_or_else(
        || checksum_label(&pkg.checksum).to_owned(),
        |d| format!("{} · {d}", checksum_label(&pkg.checksum)),
    );
    let sync_label = match sync {
        PkgbuildSyncState::CustomModified => "Custom Modified",
        PkgbuildSyncState::Missing => "Missing",
        _ => "Clean",
    };

    bento_card(p).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(34.0))
                            .rounded(px(8.0))
                            .bg(bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ui_icon(icon, 18.0, fg)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child("Checksum Trust & Security"),
                            )
                            .child(div().text_xs().font_semibold().text_color(fg).child(digest))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child(format!("PKGBUILD Sync: {sync_label}")),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(2.0))
                    .child(div().text_xs().text_color(p.text_muted).child("License"))
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(p.text_primary)
                            .child(pkg.license.as_deref().unwrap_or("Unspecified").to_owned()),
                    ),
            ),
    )
}

fn render_quick_actions_card(wb: &GhpkgWorkbench, pkg: &TrackedPackage) -> gpui_kit::Div {
    let p = &wb.palette;
    let pkg_dir = wb.paths.package_dir(&pkg.id);
    let dir_label = pkg_dir.to_string_lossy().into_owned();
    let term_ov = wb.config.terminal.clone();
    let repo_id = pkg.id.clone();

    bento_card(p)
        .child(card_header(
            p,
            "Quick Actions & Paths",
            div()
                .text_xs()
                .text_color(p.text_muted)
                .truncate()
                .child(dir_label),
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    Button::new("ov-open-dir")
                        .secondary()
                        .small()
                        .icon(Icon::new(IconName::FolderOpen))
                        .label("Open Package Folder")
                        .on_click(move |_, _, _| open_path(&pkg_dir)),
                )
                .child(
                    Button::new("ov-open-term")
                        .secondary()
                        .small()
                        .icon(Icon::new(IconName::SquareTerminal))
                        .label("Update in $TERMINAL")
                        .on_click(move |_, _, _| {
                            launch_update_in_terminal(&repo_id, term_ov.as_deref());
                        }),
                ),
        )
}

fn render_highlights_card(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let title = pkg.latest_version.as_deref().map_or_else(
        || "Latest Release Highlights".to_owned(),
        |v| format!("Latest Release Highlights ({v})"),
    );
    let view_notes = Button::new("ov-view-notes")
        .ghost()
        .small()
        .label("View full notes →")
        .on_click(cx.listener(|this, _, _, cx| {
            this.set_inspector_tab(InspectorTab::ReleaseNotes, cx);
        }));

    let card = bento_card(p).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(ui_icon(IconName::Sparkles, 14.0, p.accent))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(p.text_primary)
                            .child(title),
                    ),
            )
            .child(view_notes),
    );
    append_highlights_body(card, wb, pkg, cx)
}

fn append_highlights_body(
    mut card: gpui_kit::Div,
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let Some(rel) = wb.cached_releases.get(&pkg.id) else {
        let repo_id = pkg.id.clone();
        return card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child("Release notes not fetched yet."),
                )
                .child(
                    Button::new("ov-fetch-notes")
                        .secondary()
                        .small()
                        .icon(Icon::new(IconName::RefreshCw))
                        .label("Fetch Notes")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fetch_release_notes(repo_id.clone(), cx);
                        })),
                ),
        );
    };
    let lines: Vec<&str> = rel
        .body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(3)
        .collect();
    if lines.is_empty() {
        return card.child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("No release notes body published."),
        );
    }
    for line in lines {
        card = card.child(
            div()
                .text_xs()
                .text_color(p.text_secondary)
                .truncate()
                .child(format!("• {line}")),
        );
    }
    card
}

fn render_readiness_card(p: &WorkbenchPalette, pkg: &TrackedPackage) -> gpui_kit::Div {
    let override_count = pkg.overrides.extra_depends.len()
        + pkg.overrides.extra_makedepends.len()
        + pkg.overrides.extra_build_flags.len();
    let override_text = if override_count == 0 {
        "None".to_owned()
    } else {
        format!("{override_count} configured")
    };

    bento_card(p)
        .child(card_header(
            p,
            "Build & Dependency Readiness",
            ui_icon(IconName::CircleCheck, 15.0, p.success),
        ))
        .child(kv_row(
            p,
            "Tracking Mode",
            mode_label(pkg.mode),
            p.text_primary,
        ))
        .child(kv_row(
            p,
            "Persistent Overrides",
            &override_text,
            p.text_primary,
        ))
        .child(kv_row(p, "Polkit Helper", "Scoped pacman", p.success))
}

fn bento_card(p: &WorkbenchPalette) -> gpui_kit::Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(10.0))
}

fn card_header(
    p: &WorkbenchPalette,
    title: &'static str,
    trailing: impl IntoElement,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(p.text_muted)
                .child(title),
        )
        .child(trailing)
}

fn kv_row(
    p: &WorkbenchPalette,
    key: &'static str,
    value: &str,
    val_color: gpui_kit::Hsla,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .text_xs()
        .child(div().text_color(p.text_muted).child(key))
        .child(
            div()
                .font_medium()
                .text_color(val_color)
                .child(value.to_owned()),
        )
}
