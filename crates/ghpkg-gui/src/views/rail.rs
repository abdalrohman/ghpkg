//! Compact 48px left icon navigation rail with non-redundant workspace views and utilities.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::assets::ui_icon;
use crate::state::RailSection;
use crate::theme::WorkbenchPalette;
use crate::workbench::GhpkgWorkbench;

/// Renders the fixed-width left icon navigation rail.
pub fn render_rail(
    wb: &GhpkgWorkbench,
    _window: &mut Window,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = &wb.palette;
    let top = render_rail_top(wb, p, cx);
    let bottom = render_rail_bottom(p, cx);

    div()
        .w(px(48.0))
        .h_full()
        .flex_shrink_0()
        .py(px(10.0))
        .bg(p.bg_rail)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .child(top)
        .child(bottom)
}

fn render_rail_top(
    wb: &GhpkgWorkbench,
    p: &WorkbenchPalette,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let active = wb.active_rail;
    let has_updates = wb.update_count() > 0;
    let is_busy = wb.console.is_busy();

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .child(rail_nav_btn(
            "rail-packages",
            IconName::Package,
            active == RailSection::Packages,
            has_updates,
            p,
            cx,
            |this, window, cx| this.select_rail_section(RailSection::Packages, window, cx),
        ))
        .child(rail_nav_btn(
            "rail-discover",
            IconName::Compass,
            active == RailSection::Discover,
            false,
            p,
            cx,
            |this, window, cx| this.select_rail_section(RailSection::Discover, window, cx),
        ))
        .child(rail_nav_btn(
            "rail-queue",
            IconName::Layers,
            active == RailSection::Queue,
            is_busy,
            p,
            cx,
            |this, window, cx| this.select_rail_section(RailSection::Queue, window, cx),
        ))
        .child(rail_nav_btn(
            "rail-logs",
            IconName::Clock,
            active == RailSection::Logs,
            false,
            p,
            cx,
            |this, window, cx| this.select_rail_section(RailSection::Logs, window, cx),
        ))
}

fn render_rail_bottom(p: &WorkbenchPalette, cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    let theme_icon = if p.is_dark {
        IconName::Sun
    } else {
        IconName::Moon
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .child(rail_util_btn(
            "rail-theme",
            theme_icon,
            p,
            cx,
            |this, w, cx| {
                this.toggle_theme(w, cx);
            },
        ))
        .child(rail_util_btn(
            "rail-settings",
            IconName::Settings,
            p,
            cx,
            |this, _, cx| this.open_settings(cx),
        ))
}

fn rail_nav_btn(
    id: &'static str,
    icon: IconName,
    active: bool,
    show_dot: bool,
    p: &WorkbenchPalette,
    cx: &mut Context<'_, GhpkgWorkbench>,
    on_click: impl Fn(&mut GhpkgWorkbench, &mut Window, &mut Context<'_, GhpkgWorkbench>) + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let fg = if active { p.accent } else { p.text_muted };
    let bg = if active {
        p.accent_soft
    } else {
        gpui_kit::transparent_black()
    };
    let border = if active {
        p.accent
    } else {
        gpui_kit::transparent_black()
    };
    let hover_fill = p.bg_hover;
    let hover_ink = p.text_primary;
    let dot_color = p.accent;

    div()
        .id(id)
        .relative()
        .w(px(34.0))
        .h(px(34.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(hover_fill).text_color(hover_ink)
            }
        })
        .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
        .child(ui_icon(icon, 16.0, fg))
        .when(show_dot, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(px(99.0))
                    .bg(dot_color),
            )
        })
}

fn rail_util_btn(
    id: &'static str,
    icon: IconName,
    p: &WorkbenchPalette,
    cx: &mut Context<'_, GhpkgWorkbench>,
    on_click: impl Fn(&mut GhpkgWorkbench, &mut Window, &mut Context<'_, GhpkgWorkbench>) + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let hover_bg = p.bg_hover;
    div()
        .id(id)
        .w(px(34.0))
        .h(px(34.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
        .child(ui_icon(icon, 16.0, p.text_secondary))
}
