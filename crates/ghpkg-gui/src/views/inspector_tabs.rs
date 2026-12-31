//! `PKGBUILD` (with custom diff + persistent `Overrides`) and `Release Notes` inspector tabs.

use ghpkg_core::{PkgbuildSyncState, ReleaseInfo, RepoId, TrackedPackage};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, ParentElement as _, Styled as _, div, px};

use crate::assets::ui_icon;
use crate::theme::WorkbenchPalette;
use crate::views::format::{human_bytes, short_timestamp};
use crate::workbench::GhpkgWorkbench;

/// Renders the `PKGBUILD` tab including SHA-256 custom diff and collapsible overrides.
pub(super) fn render_pkgbuild_tab(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let pb = &wb.pkgbuild_view;
    let overrides_open = pb.overrides_open;
    let code = render_pkgbuild_code(p, &pb.content);

    let mut section = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .when(pb.sync_state == PkgbuildSyncState::CustomModified, |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(p.custom_soft)
                    .border_1()
                    .border_color(p.custom)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(p.custom)
                    .child(ui_icon(IconName::ShieldAlert, 14.0, p.custom))
                    .child(
                        "Local edits detected — regeneration is protected by SHA-256 hash tracking.",
                    ),
            )
        })
        .when_some(pb.diff.clone(), |el, diff_text| {
            el.child(render_diff_box(p, &diff_text))
        })
        .child(code)
        .child(
            Button::new("toggle-overrides")
                .secondary()
                .small()
                .icon(Icon::new(IconName::Wrench))
                .label(if overrides_open {
                    "Hide Persistent Overrides"
                } else {
                    "Edit Persistent Overrides (survive regeneration)"
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_overrides(window, cx);
                })),
        );

    if overrides_open {
        section = section.child(render_overrides_editor(wb, pkg.id.clone(), cx));
    }
    section
}

fn render_pkgbuild_code(p: &WorkbenchPalette, content: &str) -> gpui_kit::Div {
    let mut code = div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(p.bg_console)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(2.0));

    if content.is_empty() {
        return code.child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("PKGBUILD not found on disk. Click Regenerate to generate it."),
        );
    }
    for (i, line) in content.lines().enumerate() {
        code = code.child(
            div()
                .flex()
                .gap(px(10.0))
                .text_xs()
                .child(
                    div()
                        .w(px(28.0))
                        .text_color(p.text_muted)
                        .child(format!("{:>3}", i + 1)),
                )
                .child(div().text_color(p.text_console).child(line.to_owned())),
        );
    }
    code
}

fn render_overrides_editor(
    wb: &GhpkgWorkbench,
    repo_id: RepoId,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    div()
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("extra_depends (comma-separated)"),
        )
        .child(Input::new(&wb.override_depends_input).small())
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("extra_makedepends (comma-separated)"),
        )
        .child(Input::new(&wb.override_makedepends_input).small())
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("extra_build_flags (space-separated)"),
        )
        .child(Input::new(&wb.override_flags_input).small())
        .child(
            div().flex().justify_end().child(
                Button::new("save-overrides")
                    .primary()
                    .small()
                    .icon(Icon::new(IconName::Check))
                    .label("Save Overrides")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.save_overrides(&repo_id, cx);
                    })),
            ),
        )
}

/// Renders the `Release Notes` tab showing cached Markdown text and asset table.
pub(super) fn render_release_notes_tab(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let Some(rel) = wb.cached_releases.get(&pkg.id) else {
        return render_empty_release_notes(p, pkg.id.clone(), cx);
    };

    let title = if rel.name.is_empty() {
        rel.tag_name.clone()
    } else {
        format!("{} ({})", rel.name, rel.tag_name)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(ui_icon(IconName::Sparkles, 16.0, p.accent))
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(p.text_primary)
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(short_timestamp(Some(&rel.published_at))),
                ),
        )
        .child(
            div()
                .p(px(14.0))
                .rounded(px(10.0))
                .bg(p.bg_card)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .text_color(p.text_secondary)
                .child(if rel.body.trim().is_empty() {
                    "No release notes provided.".to_owned()
                } else {
                    rel.body.clone()
                }),
        )
        .when(!rel.assets.is_empty(), |el| {
            el.child(render_release_assets(p, rel))
        })
}

fn render_empty_release_notes(
    p: &WorkbenchPalette,
    repo_id: RepoId,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .p(px(20.0))
        .rounded(px(10.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .items_start()
        .gap(px(10.0))
        .child(
            div()
                .text_sm()
                .text_color(p.text_secondary)
                .child("Release notes have not been fetched in this session yet."),
        )
        .child(
            Button::new("fetch-release-notes")
                .primary()
                .small()
                .icon(Icon::new(IconName::RefreshCw))
                .label("Fetch Latest Release Notes")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fetch_release_notes(repo_id.clone(), cx);
                })),
        )
}

fn render_release_assets(p: &WorkbenchPalette, rel: &ReleaseInfo) -> gpui_kit::Div {
    let mut assets_box = div()
        .w_full()
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_xs()
                .font_semibold()
                .text_color(p.text_muted)
                .child(ui_icon(IconName::FileArchive, 13.0, p.text_muted))
                .child(format!("Release Assets ({})", rel.assets.len())),
        );
    for asset in rel.assets.iter().take(20) {
        assets_box = assets_box.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .min_w_0()
                        .child(ui_icon(IconName::Download, 12.0, p.accent))
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .truncate()
                                .child(asset.name.clone()),
                        ),
                )
                .child(
                    div()
                        .text_color(p.text_muted)
                        .flex_shrink_0()
                        .child(human_bytes(asset.size)),
                ),
        );
    }
    assets_box
}

fn render_diff_box(p: &WorkbenchPalette, diff_text: &str) -> gpui_kit::Div {
    let mut diff_box = div()
        .w_full()
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(p.bg_console)
        .border_1()
        .border_color(p.custom)
        .flex()
        .flex_col()
        .gap(px(1.0));
    for line in diff_text.lines().take(120) {
        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
            (p.diff_add_bg, p.success)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (p.diff_del_bg, p.danger)
        } else {
            (gpui_kit::transparent_black(), p.text_console)
        };
        diff_box = diff_box.child(div().bg(bg).text_xs().text_color(fg).child(line.to_owned()));
    }
    diff_box
}
