//! Root `Render` layout and keyboard action bindings for [`GhpkgWorkbench`].

use gpui_kit::component::{h_resizable, resizable_panel, v_resizable, window_corner_radii};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    Window, div, px,
};

use crate::actions::{
    BuildSelected, CheckUpdates, DismissOverlay, EditPkgbuild, FocusOmniBar, OpenSettings,
    QuitWindow, SelectNextPackage, SelectPrevPackage, TabOverview, TabPkgbuild, TabReleaseNotes,
    ToggleConsole, UpdateAll, WORKBENCH_CONTEXT,
};
use crate::state::{ActiveModal, InspectorTab};
use crate::views::console::{render_console_collapsed, render_console_expanded};
use crate::views::format::launch_editor_on_pkgbuild;
use crate::views::inspector::render_inspector;
use crate::views::modals::render_active_modal;
use crate::views::omni_popover::render_omni_popover;
use crate::views::rail::render_rail;
use crate::views::sidebar::render_sidebar;
use crate::views::titlebar::render_titlebar;
use crate::workbench::GhpkgWorkbench;

impl Render for GhpkgWorkbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let p = self.palette;
        let radii = window_corner_radii(window, cx);
        let popover = render_omni_popover(self, cx);
        let modal = render_active_modal(self, cx);
        let root = self.build_root_actions(cx);
        let console_open = self.console.is_open;
        let split = self.render_resizable_workspace(window, cx);

        root.relative()
            .w_full()
            .h_full()
            .bg(p.bg_app)
            .text_color(p.text_primary)
            .rounded_tl(radii.top_left)
            .rounded_tr(radii.top_right)
            .rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(render_titlebar(self, window, cx))
            .when_some(popover, gpui_kit::ParentElement::child)
            .child(div().flex_1().w_full().min_h_0().child(split))
            .when(!console_open, |el| {
                el.child(render_console_collapsed(self, cx))
            })
            .when_some(modal, gpui_kit::ParentElement::child)
    }
}

impl GhpkgWorkbench {
    fn render_resizable_workspace(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let console_open = self.console.is_open;
        let main_row = div()
            .w_full()
            .h_full()
            .flex()
            .overflow_hidden()
            .child(render_rail(self, window, cx))
            .child(
                div().flex_1().h_full().min_w_0().child(
                    h_resizable("workbench-h-split")
                        .with_state(&self.sidebar_resize_state)
                        .child(
                            resizable_panel()
                                .size(px(310.0))
                                .size_range(px(220.0)..px(520.0))
                                .fixed()
                                .child(
                                    div()
                                        .w_full()
                                        .h_full()
                                        .overflow_hidden()
                                        .child(render_sidebar(self, cx)),
                                ),
                        )
                        .child(
                            resizable_panel().size_range(px(460.0)..Pixels::MAX).child(
                                div()
                                    .w_full()
                                    .h_full()
                                    .overflow_hidden()
                                    .child(render_inspector(self, cx)),
                            ),
                        ),
                ),
            );

        v_resizable("workbench-v-split")
            .with_state(&self.console_resize_state)
            .child(
                resizable_panel()
                    .size_range(px(280.0)..Pixels::MAX)
                    .child(main_row),
            )
            .child(
                resizable_panel()
                    .visible(console_open)
                    .size(px(180.0))
                    .size_range(px(110.0)..px(460.0))
                    .fixed()
                    .child(
                        div()
                            .w_full()
                            .h_full()
                            .overflow_hidden()
                            .child(render_console_expanded(self, cx)),
                    ),
            )
    }

    fn build_root_actions(&self, cx: &mut Context<'_, Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id("ghpkg-root")
            .key_context(WORKBENCH_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &FocusOmniBar, window, cx| {
                this.omni_input.update(cx, |s, cx| s.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &SelectPrevPackage, _, cx| {
                this.step_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextPackage, _, cx| {
                this.step_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &TabOverview, _, cx| {
                this.set_inspector_tab(InspectorTab::Overview, cx);
            }))
            .on_action(cx.listener(|this, _: &TabPkgbuild, _, cx| {
                this.set_inspector_tab(InspectorTab::Pkgbuild, cx);
            }))
            .on_action(cx.listener(|this, _: &TabReleaseNotes, _, cx| {
                this.set_inspector_tab(InspectorTab::ReleaseNotes, cx);
            }))
            .on_action(cx.listener(|this, _: &CheckUpdates, _, cx| {
                this.start_update_check(cx);
            }))
            .on_action(cx.listener(|this, _: &BuildSelected, _, cx| {
                if let Some(id) = this.selected_repo.clone() {
                    this.prepare_build_for(&id, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &UpdateAll, _, cx| {
                this.start_update_all(cx);
            }))
            .on_action(cx.listener(|this, _: &EditPkgbuild, _, _| {
                if let Some(id) = &this.selected_repo {
                    let pb = this.paths.pkgbuild_file(id);
                    launch_editor_on_pkgbuild(
                        &pb,
                        this.config.editor.as_deref(),
                        this.config.terminal.as_deref(),
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleConsole, _, cx| {
                this.console.is_open = !this.console.is_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.open_settings(cx);
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, window, cx| {
                if this.modal.is_open() {
                    this.modal = ActiveModal::None;
                    cx.notify();
                } else if this.omni.is_popover_open() {
                    this.dismiss_omni(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &QuitWindow, window, cx| {
                this.request_close_window(window, cx);
            }))
    }
}
