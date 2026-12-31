//! Frameless custom titlebar with Arch Prism Forge logo, Omni-Bar, and custom window controls.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};

use crate::assets::{LOGO_ASSET_PATH, ui_icon};
use crate::theme::WorkbenchPalette;
use crate::workbench::GhpkgWorkbench;

/// Renders the frameless custom titlebar with branding, Omni-Bar, actions, and window controls.
pub fn render_titlebar(
    wb: &GhpkgWorkbench,
    window: &mut Window,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = wb.palette;
    let update_count = wb.update_count();
    let checking = wb.is_checking;
    let busy = wb.console.is_busy();
    let is_maximized = window.is_maximized();

    TitleBar::new()
        .window_controls(false)
        .h(px(44.0))
        .pl(px(12.0))
        .pr(px(10.0))
        .gap(px(12.0))
        .bg(p.bg_rail)
        .border_color(p.border)
        .child(render_brand_mark(&p))
        .child(render_omni_bar(wb, &p, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(render_titlebar_actions(update_count, checking, busy, cx))
                .child(div().w(px(1.0)).h(px(18.0)).bg(p.border))
                .child(render_window_controls(&p, is_maximized, cx)),
        )
}

fn render_brand_mark(p: &WorkbenchPalette) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .flex_shrink_0()
        .child(
            img(LOGO_ASSET_PATH)
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(5.0)),
        )
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(p.text_primary)
                .child("ghpkg"),
        )
        .child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(p.bg_input)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .text_color(p.text_muted)
                .child("x86_64"),
        )
}

fn render_omni_bar(
    wb: &GhpkgWorkbench,
    p: &WorkbenchPalette,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex_1()
        .min_w(px(220.0))
        .max_w(px(560.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex_1()
                .h(px(30.0))
                .px(px(8.0))
                .rounded(px(8.0))
                .bg(p.bg_input)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(ui_icon(IconName::Search, 14.0, p.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&wb.omni_input).small()),
                )
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(p.border)
                        .text_xs()
                        .text_color(p.text_muted)
                        .child("Ctrl+K"),
                ),
        )
        .when_some(wb.omni.ready_repo().cloned(), |el, repo_id| {
            el.child(
                Button::new("omni-inspect-go")
                    .primary()
                    .small()
                    .icon(Icon::new(IconName::Sparkles))
                    .label(format!("Inspect {}", repo_id.repo()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.trigger_omni_inspect(repo_id.clone(), window, cx);
                    })),
            )
        })
}

fn render_titlebar_actions(
    update_count: usize,
    checking: bool,
    busy: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            Button::new("check-updates")
                .secondary()
                .small()
                .icon(Icon::new(IconName::RefreshCw))
                .loading(checking)
                .disabled(checking)
                .label(if checking {
                    "Checking..."
                } else {
                    "Check Updates"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.start_update_check(cx);
                })),
        )
        .when(update_count > 0, |el| {
            el.child(
                Button::new("update-all")
                    .primary()
                    .small()
                    .icon(Icon::new(IconName::Download))
                    .disabled(busy)
                    .label(format!("Update All ({update_count})"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_update_all(cx);
                    })),
            )
        })
}

fn render_window_controls(
    p: &WorkbenchPalette,
    is_maximized: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let max_icon = if is_maximized {
        IconName::WindowRestore
    } else {
        IconName::WindowMaximize
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(win_ctrl_btn(
            "win-min",
            IconName::WindowMinimize,
            false,
            p,
            cx,
            |_, window, _| window.minimize_window(),
        ))
        .child(win_ctrl_btn(
            "win-max",
            max_icon,
            false,
            p,
            cx,
            |_, w, _| {
                w.zoom_window();
            },
        ))
        .child(win_ctrl_btn(
            "win-close",
            IconName::WindowClose,
            true,
            p,
            cx,
            GhpkgWorkbench::request_close_window,
        ))
}

fn win_ctrl_btn(
    id: &'static str,
    icon: IconName,
    is_close: bool,
    p: &WorkbenchPalette,
    cx: &mut Context<'_, GhpkgWorkbench>,
    action: impl Fn(&mut GhpkgWorkbench, &mut Window, &mut Context<'_, GhpkgWorkbench>) + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let hover_fill = if is_close { p.danger } else { p.bg_hover };
    let hover_ink = if is_close {
        if p.is_dark {
            gpui_kit::rgb(0x0069_0005).into()
        } else {
            gpui_kit::rgb(0x00FF_FFFF).into()
        }
    } else {
        p.text_primary
    };
    let hover_border = if is_close { p.danger } else { p.border_strong };

    div()
        .id(id)
        .w(px(26.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(p.bg_card)
        .border_1()
        .border_color(p.border)
        .text_color(p.text_secondary)
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| {
            s.bg(hover_fill)
                .border_color(hover_border)
                .text_color(hover_ink)
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .child(Icon::new(icon).w(px(13.0)).h(px(13.0)))
}
