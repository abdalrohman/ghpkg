//! Right inspector pane (`Overview`, `PKGBUILD`, and `Release Notes`).

use ghpkg_core::{ChecksumTrust, PkgbuildSyncState, TrackedPackage, TrackingMode};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::state::InspectorTab;
use crate::theme::WorkbenchPalette;
use crate::views::format::{
    checksum_label, format_badge, launch_editor_on_pkgbuild, launch_update_in_terminal, mode_label,
    open_path, open_url, short_timestamp,
};
use crate::views::inspector_tabs::{render_pkgbuild_tab, render_release_notes_tab};
use crate::workbench::GhpkgWorkbench;

/// Renders the right Inspector pane for the currently selected package (or empty state).
pub fn render_inspector(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = &wb.palette;
    let Some(pkg) = wb.selected_package().cloned() else {
        return div()
            .flex_1()
            .h_full()
            .bg(p.bg_panel)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_base()
                    .text_color(p.text_primary)
                    .child("Select or Add a GitHub Package"),
            )
            .child(
                div().text_xs().text_color(p.text_muted).child(
                    "Paste owner/repo or https://github.com/... into the Omni-Bar (Ctrl+K).",
                ),
            );
    };

    let header = render_header(wb, &pkg, cx);
    let tabs = render_tab_bar(wb, cx);
    let body = match wb.inspector_tab {
        InspectorTab::Overview => render_overview(wb, &pkg),
        InspectorTab::Pkgbuild => render_pkgbuild_tab(wb, &pkg, cx),
        InspectorTab::ReleaseNotes => render_release_notes_tab(wb, &pkg, cx),
    };

    div()
        .flex_1()
        .h_full()
        .bg(p.bg_panel)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(tabs)
        .child(
            div()
                .id("inspector-scroll")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .p(px(18.0))
                .child(body),
        )
}

fn render_header(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let is_custom = wb.pkgbuild_view.sync_state == PkgbuildSyncState::CustomModified;
    div()
        .w_full()
        .px(px(18.0))
        .py(px(14.0))
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(render_header_top(p, pkg, is_custom))
        .child(render_header_actions(wb, pkg, cx))
}

fn render_header_top(p: &WorkbenchPalette, pkg: &TrackedPackage, is_custom: bool) -> gpui_kit::Div {
    let url = pkg.url.clone();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_lg()
                                .text_color(p.text_primary)
                                .child(pkg.id.to_string()),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(p.accent_soft)
                                .text_xs()
                                .text_color(p.accent_bright)
                                .child(mode_label(pkg.mode)),
                        )
                        .when(is_custom, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(p.custom_soft)
                                    .text_xs()
                                    .text_color(p.custom)
                                    .child("Custom PKGBUILD"),
                            )
                        }),
                )
                .child(div().text_xs().text_color(p.text_secondary).child(
                    if pkg.description.is_empty() {
                        pkg.url.clone()
                    } else {
                        pkg.description.clone()
                    },
                )),
        )
        .child(
            Button::new("hdr-open-github")
                .ghost()
                .small()
                .label("Open GitHub ↗")
                .on_click(move |_, _, _| open_url(&url)),
        )
}

fn render_header_actions(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let busy = wb.console.is_busy();
    let repo_id = pkg.id.clone();
    let next_mode = if pkg.mode == TrackingMode::Release {
        TrackingMode::GitCommit
    } else {
        TrackingMode::Release
    };
    let pb_path = wb.paths.pkgbuild_file(&pkg.id);
    let editor_ov = wb.config.editor.clone();
    let term_ov = wb.config.terminal.clone();

    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            Button::new("hdr-build")
                .primary()
                .small()
                .disabled(busy)
                .label(if pkg.update_available {
                    "Update Package"
                } else if pkg.installed_version.is_some() {
                    "Rebuild"
                } else {
                    "Build & Install"
                })
                .on_click(cx.listener({
                    let id = repo_id.clone();
                    move |this, _, _, cx| this.prepare_build_for(&id, cx)
                })),
        )
        .child(
            Button::new("hdr-edit")
                .secondary()
                .small()
                .label("Edit PKGBUILD")
                .on_click(move |_, _, _| {
                    launch_editor_on_pkgbuild(&pb_path, editor_ov.as_deref(), term_ov.as_deref());
                }),
        )
        .child(
            Button::new("hdr-regen")
                .secondary()
                .small()
                .label("Regenerate")
                .on_click(cx.listener({
                    let id = repo_id.clone();
                    move |this, _, _, cx| this.regenerate_pkgbuild(id.clone(), false, cx)
                })),
        )
        .child(
            Button::new("hdr-mode")
                .ghost()
                .small()
                .label(format!("Switch to {}", mode_label(next_mode)))
                .on_click(cx.listener({
                    let id = repo_id.clone();
                    move |this, _, _, cx| this.switch_mode(id.clone(), next_mode, cx)
                })),
        )
        .child(
            Button::new("hdr-remove")
                .danger()
                .small()
                .label("Remove")
                .on_click(cx.listener({
                    let id = repo_id;
                    move |this, _, _, cx| this.open_remove_modal(id.clone(), cx)
                })),
        )
}

fn render_tab_bar(wb: &GhpkgWorkbench, cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    let p = &wb.palette;
    let tabs = [
        (InspectorTab::Overview, "1 · Overview"),
        (InspectorTab::Pkgbuild, "2 · PKGBUILD"),
        (InspectorTab::ReleaseNotes, "3 · Release Notes"),
    ];
    let mut row = div()
        .w_full()
        .px(px(18.0))
        .h(px(36.0))
        .border_b_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(4.0));

    for (idx, (tab, label)) in tabs.into_iter().enumerate() {
        let active = wb.inspector_tab == tab;
        row = row.child(
            Button::new(("tab-btn", idx))
                .small()
                .with_variant(if active {
                    gpui_kit::component::button::ButtonVariant::Secondary
                } else {
                    gpui_kit::component::button::ButtonVariant::Ghost
                })
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_inspector_tab(tab, cx);
                })),
        );
    }
    row
}

fn render_overview(wb: &GhpkgWorkbench, pkg: &TrackedPackage) -> gpui_kit::Div {
    let p = &wb.palette;
    let pkg_dir = wb.paths.package_dir(&pkg.id);
    let term_ov = wb.config.terminal.clone();
    let repo_id = pkg.id.clone();
    let verified = matches!(pkg.checksum, ChecksumTrust::Verified { .. });

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(p.bg_elevated)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(kv_row(p, "Arch package", &pkg.pkgname))
                .child(kv_row(
                    p,
                    "Installed version",
                    pkg.installed_version.as_deref().unwrap_or("Not installed"),
                ))
                .child(kv_row(
                    p,
                    "Latest upstream",
                    pkg.latest_version.as_deref().unwrap_or("Unknown"),
                ))
                .child(kv_row(p, "Candidate format", format_badge(pkg.format)))
                .child(kv_row(p, "Branch", &pkg.branch))
                .child(kv_row(
                    p,
                    "Asset",
                    pkg.asset_name.as_deref().unwrap_or("Source archive / git"),
                ))
                .child(kv_row_colored(
                    p,
                    "Checksum trust",
                    checksum_label(&pkg.checksum),
                    if verified { p.success } else { p.warning },
                ))
                .child(kv_row(
                    p,
                    "License",
                    pkg.license.as_deref().unwrap_or("Unspecified"),
                ))
                .child(kv_row(
                    p,
                    "Last checked",
                    &short_timestamp(pkg.last_checked.as_deref()),
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    Button::new("ov-open-dir")
                        .secondary()
                        .small()
                        .label("Open Package Folder")
                        .on_click(move |_, _, _| open_path(&pkg_dir)),
                )
                .child(
                    Button::new("ov-open-term")
                        .secondary()
                        .small()
                        .label("Update in $TERMINAL")
                        .on_click(move |_, _, _| {
                            launch_update_in_terminal(&repo_id, term_ov.as_deref());
                        }),
                ),
        )
}

fn kv_row(p: &WorkbenchPalette, key: &str, value: &str) -> gpui_kit::Div {
    kv_row_colored(p, key, value, p.text_primary)
}

fn kv_row_colored(
    p: &WorkbenchPalette,
    key: &str,
    value: &str,
    val_color: gpui_kit::Hsla,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .text_xs()
        .child(div().text_color(p.text_muted).child(key.to_owned()))
        .child(div().text_color(val_color).child(value.to_owned()))
}
