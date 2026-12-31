//! Resizable tracked packages sidebar with filter pills, semantic badges, and API telemetry.

use ghpkg_core::{ChecksumTrust, TrackedPackage, TrackingMode};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::assets::ui_icon;
use crate::state::SidebarFilter;
use crate::theme::WorkbenchPalette;
use crate::views::format::{format_badge, format_icon, short_timestamp};
use crate::workbench::GhpkgWorkbench;

/// Renders the sidebar content filling its resizable panel slot.
pub fn render_sidebar(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = &wb.palette;
    let pills = render_pills(wb, cx);
    let list = render_package_list(wb, cx);
    let footer = render_footer(wb);

    div()
        .w_full()
        .h_full()
        .bg(p.bg_sidebar)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(pills)
        .child(list)
        .child(footer)
}

fn render_pills(wb: &GhpkgWorkbench, cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    let p = &wb.palette;
    let update_count = wb.update_count();
    let mut pills = div()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .flex()
        .flex_wrap()
        .gap(px(4.0))
        .border_b_1()
        .border_color(p.border);

    for filter in SidebarFilter::ALL {
        let active = wb.sidebar_filter == filter;
        let label = if filter == SidebarFilter::Updates && update_count > 0 {
            format!("Updates ({update_count})")
        } else {
            filter.label().to_owned()
        };
        pills = pills.child(
            Button::new(("pill", filter as usize))
                .small()
                .with_variant(if active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sidebar_filter = filter;
                    this.ensure_valid_selection();
                    cx.notify();
                })),
        );
    }
    pills
}

fn render_package_list(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = &wb.palette;
    let visible = wb.filtered_packages();
    let mut list = div()
        .id("sidebar-pkg-list")
        .flex_1()
        .w_full()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(6.0));

    if visible.is_empty() {
        return list.child(render_empty_state(p, wb.packages.is_empty()));
    }
    for (idx, pkg) in visible.iter().enumerate() {
        let selected = wb.selected_repo.as_ref() == Some(&pkg.id);
        let is_custom = wb.is_custom_pkgbuild(&pkg.id);
        list = list.child(render_pkg_row(p, pkg, idx, selected, is_custom, cx));
    }
    list
}

fn render_empty_state(p: &WorkbenchPalette, no_packages: bool) -> gpui_kit::Div {
    div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .child(ui_icon(IconName::Package, 22.0, p.text_muted))
        .child(
            div()
                .text_sm()
                .text_color(p.text_secondary)
                .child(if no_packages {
                    "No packages tracked yet"
                } else {
                    "No matching packages"
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child("Paste owner/repo or a GitHub URL in the Omni-Bar (Ctrl+K)."),
        )
}

fn render_pkg_row(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    idx: usize,
    selected: bool,
    is_custom: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let repo_id = pkg.id.clone();
    let hover_bg = if selected { p.bg_selected } else { p.bg_hover };
    let border_col = if selected { p.accent } else { p.border };
    let row_bg = if selected { p.bg_selected } else { p.bg_card };

    div()
        .id(("pkg-row", idx))
        .relative()
        .w_full()
        .px(px(10.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(row_bg)
        .border_1()
        .border_color(border_col)
        .hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_package(repo_id.clone(), cx);
        }))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(render_pkg_row_top(p, pkg, is_custom, selected))
        .child(render_pkg_row_bottom(p, pkg))
}

fn render_pkg_row_top(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    is_custom: bool,
    selected: bool,
) -> gpui_kit::Div {
    let source_icon = if pkg.mode == TrackingMode::GitCommit {
        IconName::GitBranch
    } else {
        IconName::Package
    };
    let icon_color = if selected {
        p.accent
    } else if pkg.mode == TrackingMode::GitCommit {
        p.accent_bright
    } else {
        p.text_muted
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .child(ui_icon(source_icon, 14.0, icon_color))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(p.text_primary)
                        .truncate()
                        .child(pkg.id.to_string()),
                ),
        )
        .child(render_row_primary_badge(p, pkg, is_custom))
}

fn render_row_primary_badge(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    is_custom: bool,
) -> gpui_kit::Div {
    if pkg.update_available {
        return div()
            .flex_shrink_0()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(99.0))
            .bg(p.accent_soft)
            .flex()
            .items_center()
            .gap(px(3.0))
            .text_xs()
            .font_medium()
            .text_color(p.accent_ink)
            .child(ui_icon(IconName::ArrowUpRight, 11.0, p.accent_ink))
            .child("Update Ready");
    }
    if is_custom {
        return div()
            .flex_shrink_0()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(99.0))
            .bg(p.custom_soft)
            .text_xs()
            .font_medium()
            .text_color(p.custom)
            .child("Custom PKGBUILD");
    }
    div()
        .flex_shrink_0()
        .text_xs()
        .text_color(p.text_muted)
        .child(
            pkg.installed_version
                .as_deref()
                .unwrap_or("untracked")
                .to_owned(),
        )
}

fn render_pkg_row_bottom(p: &WorkbenchPalette, pkg: &TrackedPackage) -> gpui_kit::Div {
    let installed = pkg.installed_version.as_deref().unwrap_or("not installed");
    let latest = pkg.latest_version.as_deref().unwrap_or("—");
    let (left_icon, left_color, left_text) = if pkg.update_available {
        (
            IconName::ArrowUpRight,
            p.accent,
            format!("{installed} → {latest}"),
        )
    } else if matches!(pkg.checksum, ChecksumTrust::Verified { .. }) {
        (
            IconName::ShieldCheck,
            p.success,
            "SHA-256 verified".to_owned(),
        )
    } else if matches!(pkg.checksum, ChecksumTrust::Unverified) && pkg.mode == TrackingMode::Release
    {
        (
            IconName::ShieldAlert,
            p.warning,
            "SKIP (unverified)".to_owned(),
        )
    } else if pkg.mode == TrackingMode::GitCommit {
        (IconName::GitBranch, p.accent_bright, "Git".to_owned())
    } else {
        (IconName::CircleCheck, p.text_muted, "Up to date".to_owned())
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_xs()
                .text_color(left_color)
                .child(ui_icon(left_icon, 12.0, left_color))
                .child(left_text),
        )
        .child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(p.bg_input)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_xs()
                .text_color(p.text_secondary)
                .child(ui_icon(format_icon(pkg.format), 11.0, p.text_muted))
                .child(format_badge(pkg.format)),
        )
}

fn render_footer(wb: &GhpkgWorkbench) -> gpui_kit::Div {
    let p = &wb.palette;
    let last_check = short_timestamp(wb.last_checked.as_deref());
    let rate_text = wb.rate_limit.as_ref().map_or_else(
        || "API: ready".to_owned(),
        |r| format!("API: {}/{}", r.remaining, r.limit),
    );
    let rate_low = wb.rate_limit.as_ref().is_some_and(|r| r.remaining < 10);

    div()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(p.border)
        .bg(p.bg_rail)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_color(p.text_muted)
                .child(ui_icon(IconName::Clock, 12.0, p.text_muted))
                .child(format!("Checked: {last_check}")),
        )
        .child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(99.0))
                .bg(if rate_low {
                    p.warning_soft
                } else {
                    p.success_soft
                })
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_color(if rate_low { p.warning } else { p.success })
                .child(ui_icon(
                    IconName::Activity,
                    11.0,
                    if rate_low { p.warning } else { p.success },
                ))
                .child(rate_text),
        )
}
