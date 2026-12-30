//! Left sidebar listing tracked GitHub packages, filter pills, and API rate-limit telemetry.

use ghpkg_core::{TrackedPackage, TrackingMode};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::state::SidebarFilter;
use crate::theme::WorkbenchPalette;
use crate::views::format::{format_badge, short_timestamp};
use crate::workbench::GhpkgWorkbench;

/// Renders the fixed left sidebar (~292px) with filter pills and package list.
pub fn render_sidebar(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = &wb.palette;
    let pills = render_pills(wb, cx);
    let list = render_package_list(wb, cx);
    let footer = render_footer(wb);

    div()
        .w(px(292.0))
        .h_full()
        .bg(p.bg_sidebar)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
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
                    gpui_kit::component::button::ButtonVariant::Primary
                } else {
                    gpui_kit::component::button::ButtonVariant::Ghost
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
        .overflow_y_scroll()
        .p(px(6.0))
        .flex()
        .flex_col()
        .gap(px(3.0));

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
        .gap(px(4.0))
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
                .child("Paste owner/repo or a GitHub URL into the Omni-Bar above (Ctrl+K)."),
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
    let dot_color = if pkg.update_available {
        p.warning
    } else if is_custom {
        p.custom
    } else if pkg.mode == TrackingMode::GitCommit {
        p.accent_bright
    } else if pkg.installed_version.is_some() {
        p.success
    } else {
        p.text_muted
    };
    let repo_id = pkg.id.clone();
    let hover_bg = if selected { p.bg_selected } else { p.bg_hover };

    div()
        .id(("pkg-row", idx))
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if selected {
            p.bg_selected
        } else {
            gpui_kit::transparent_black()
        })
        .border_1()
        .border_color(if selected {
            p.accent
        } else {
            gpui_kit::transparent_black()
        })
        .hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_package(repo_id.clone(), cx);
        }))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(render_pkg_row_top(p, pkg, dot_color))
        .child(render_pkg_row_bottom(p, pkg))
}

fn render_pkg_row_top(
    p: &WorkbenchPalette,
    pkg: &TrackedPackage,
    dot_color: gpui_kit::Hsla,
) -> gpui_kit::Div {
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
                .child(div().w(px(7.0)).h(px(7.0)).rounded(px(99.0)).bg(dot_color))
                .child(
                    div()
                        .text_sm()
                        .text_color(p.text_primary)
                        .child(pkg.repo.clone()),
                ),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(p.bg_input)
                .text_xs()
                .text_color(p.text_secondary)
                .child(format_badge(pkg.format)),
        )
}

fn render_pkg_row_bottom(p: &WorkbenchPalette, pkg: &TrackedPackage) -> gpui_kit::Div {
    let installed = pkg.installed_version.as_deref().unwrap_or("not installed");
    let latest = pkg.latest_version.as_deref().unwrap_or("—");
    div()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .text_color(p.text_muted)
        .child(pkg.owner.clone())
        .child(
            div()
                .text_color(if pkg.update_available {
                    p.warning
                } else {
                    p.text_muted
                })
                .child(if pkg.update_available {
                    format!("{installed} → {latest}")
                } else {
                    installed.to_owned()
                }),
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
        .py(px(7.0))
        .border_t_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .text_color(p.text_muted)
                .child(format!("Checked: {last_check}")),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(if rate_low { p.warning_soft } else { p.bg_input })
                .text_color(if rate_low {
                    p.warning
                } else {
                    p.text_secondary
                })
                .child(rate_text),
        )
}
