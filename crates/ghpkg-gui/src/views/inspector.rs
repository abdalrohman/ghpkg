//! Right Inspector pane with Mission Control Bento v2 header, icon tabs, and Overview grid.

use ghpkg_core::{ChecksumTrust, PkgbuildSyncState, TrackedPackage, TrackingMode};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::assets::ui_icon;
use crate::state::InspectorTab;
use crate::theme::WorkbenchPalette;
use crate::views::format::{checksum_label, launch_editor_on_pkgbuild, mode_label, open_url};
use crate::views::inspector_bento::render_overview;
use crate::views::inspector_tabs::{render_pkgbuild_tab, render_release_notes_tab};
use crate::workbench::GhpkgWorkbench;

/// Renders the right Inspector pane filling its resizable panel slot.
pub fn render_inspector(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = &wb.palette;
    let Some(pkg) = wb.selected_package().cloned() else {
        return render_empty_inspector(p);
    };

    let header = render_header(wb, &pkg, cx);
    let toolbar = render_tab_and_action_bar(wb, &pkg, cx);
    let body = match wb.inspector_tab {
        InspectorTab::Overview => render_overview(wb, &pkg, cx),
        InspectorTab::Pkgbuild => render_pkgbuild_tab(wb, &pkg, cx),
        InspectorTab::ReleaseNotes => render_release_notes_tab(wb, &pkg, cx),
    };

    div()
        .w_full()
        .h_full()
        .bg(p.bg_panel)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(toolbar)
        .child(
            div()
                .id("inspector-scroll")
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.0))
                .child(body),
        )
}

fn render_empty_inspector(p: &WorkbenchPalette) -> gpui_kit::Div {
    div()
        .w_full()
        .h_full()
        .bg(p.bg_panel)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(ui_icon(IconName::Package, 28.0, p.text_muted))
        .child(
            div()
                .text_base()
                .font_semibold()
                .text_color(p.text_primary)
                .child("Select or Add a GitHub Package"),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("Paste owner/repo or https://github.com/... into the Omni-Bar (Ctrl+K)."),
        )
}

fn render_header(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let is_custom = wb.pkgbuild_view.sync_state == PkgbuildSyncState::CustomModified;
    let verified = matches!(pkg.checksum, ChecksumTrust::Verified { .. });
    let busy = wb.console.is_busy();
    let url = pkg.url.clone();
    let repo_id = pkg.id.clone();

    div()
        .w_full()
        .px(px(16.0))
        .pt(px(14.0))
        .pb(px(10.0))
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .child(render_header_meta(p, pkg, is_custom, verified))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(
                    Button::new("hdr-open-github")
                        .secondary()
                        .small()
                        .icon(Icon::new(IconName::ExternalLink))
                        .label("Open GitHub")
                        .on_click(move |_, _, _| open_url(&url)),
                )
                .child(
                    Button::new("hdr-build")
                        .primary()
                        .small()
                        .icon(Icon::new(IconName::Download))
                        .disabled(busy)
                        .label(if pkg.update_available {
                            "Update Package"
                        } else if pkg.installed_version.is_some() {
                            "Rebuild"
                        } else {
                            "Build & Install"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.prepare_build_for(&repo_id, cx);
                        })),
                ),
        )
}

fn render_header_meta(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    is_custom: bool,
    verified: bool,
) -> gpui_kit::Div {
    let mode_icon = if pkg.mode == TrackingMode::GitCommit {
        IconName::GitBranch
    } else {
        IconName::Tag
    };
    let (trust_fill, trust_ink, trust_icon) = if verified {
        (p.success_soft, p.success, IconName::ShieldCheck)
    } else {
        (p.warning_soft, p.warning, IconName::ShieldAlert)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_lg()
                        .font_bold()
                        .text_color(p.text_primary)
                        .child(pkg.id.to_string()),
                )
                .child(badge_pill(
                    p.accent_soft,
                    p.accent_ink,
                    mode_icon,
                    mode_label(pkg.mode),
                ))
                .child(badge_pill(
                    trust_fill,
                    trust_ink,
                    trust_icon,
                    checksum_label(&pkg.checksum),
                ))
                .when(is_custom, |el| {
                    el.child(badge_pill(
                        p.custom_soft,
                        p.custom,
                        IconName::Pencil,
                        "Custom PKGBUILD",
                    ))
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_secondary)
                .child(if pkg.description.is_empty() {
                    pkg.url.clone()
                } else {
                    pkg.description.clone()
                }),
        )
}

fn render_tab_and_action_bar(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    div()
        .w_full()
        .px(px(16.0))
        .py(px(6.0))
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(render_tabs(wb, cx))
        .child(render_secondary_actions(wb, pkg, cx))
}

fn render_tabs(wb: &GhpkgWorkbench, cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    let p = &wb.palette;
    let tabs = [
        (
            InspectorTab::Overview,
            IconName::LayoutDashboard,
            "Overview",
        ),
        (InspectorTab::Pkgbuild, IconName::Code, "PKGBUILD"),
        (
            InspectorTab::ReleaseNotes,
            IconName::FileText,
            "Release Notes",
        ),
    ];
    let mut row = div().flex().items_center().gap(px(4.0));
    for (idx, (tab, icon, label)) in tabs.into_iter().enumerate() {
        let active = wb.inspector_tab == tab;
        let fg = if active { p.accent } else { p.text_secondary };
        let border_col = if active {
            p.accent
        } else {
            gpui_kit::transparent_black()
        };
        row = row.child(
            div()
                .id(("tab-btn", idx))
                .px(px(10.0))
                .py(px(6.0))
                .cursor_pointer()
                .border_b_2()
                .border_color(border_col)
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_xs()
                .font_medium()
                .text_color(fg)
                .hover(move |s| s.text_color(p.text_primary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_inspector_tab(tab, cx);
                }))
                .child(ui_icon(icon, 14.0, fg))
                .child(label),
        );
    }
    row
}

fn render_secondary_actions(
    wb: &GhpkgWorkbench,
    pkg: &TrackedPackage,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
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
            Button::new("hdr-edit")
                .secondary()
                .small()
                .icon(Icon::new(IconName::SquarePen))
                .label("Edit PKGBUILD")
                .on_click(move |_, _, _| {
                    launch_editor_on_pkgbuild(&pb_path, editor_ov.as_deref(), term_ov.as_deref());
                }),
        )
        .child(
            Button::new("hdr-regen")
                .secondary()
                .small()
                .icon(Icon::new(IconName::RefreshCw))
                .label("Regenerate")
                .on_click(cx.listener({
                    let id = repo_id.clone();
                    move |this, _, _, cx| this.regenerate_pkgbuild(id.clone(), false, cx)
                })),
        )
        .child(
            Button::new("hdr-mode")
                .secondary()
                .small()
                .icon(Icon::new(IconName::GitBranch))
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
                .icon(Icon::new(IconName::Delete))
                .label("Remove")
                .on_click(cx.listener({
                    let id = repo_id;
                    move |this, _, _, cx| this.open_remove_modal(id.clone(), cx)
                })),
        )
}

pub(super) fn badge_pill(
    bg: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
    icon: IconName,
    label: &'static str,
) -> gpui_kit::Div {
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(99.0))
        .bg(bg)
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_xs()
        .font_medium()
        .text_color(fg)
        .child(ui_icon(icon, 11.0, fg))
        .child(label)
}
