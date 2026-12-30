//! Single active modal overlay renderer (`ActiveModal`).

use ghpkg_core::ThemeMode;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px,
};

use crate::state::ActiveModal;
use crate::workbench::GhpkgWorkbench;

/// Renders the currently active modal sheet above the workbench scrim, if any.
pub fn render_active_modal(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> Option<gpui_kit::Div> {
    if !wb.modal.is_open() {
        return None;
    }
    let p = wb.palette;

    let card = match &wb.modal {
        ActiveModal::None => return None,
        ActiveModal::ConfirmBuild(plan) => render_confirm_build(wb, plan, cx),
        ActiveModal::ConfirmRemove {
            repo_id,
            installed_pkgname,
            also_uninstall,
        } => render_confirm_remove(
            wb,
            repo_id,
            installed_pkgname.as_deref(),
            *also_uninstall,
            cx,
        ),
        ActiveModal::CustomPkgbuildDiff {
            repo_id,
            unified_diff,
        } => render_custom_diff(wb, repo_id, unified_diff, cx),
        ActiveModal::Settings(draft) => render_settings(wb, draft, cx),
        ActiveModal::ConfirmCloseWhileBuilding => render_confirm_close(wb, cx),
    };

    Some(
        div()
            .absolute()
            .inset_0()
            .bg(p.scrim)
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(620.0))
                    .p(px(20.0))
                    .rounded(px(10.0))
                    .bg(p.bg_elevated)
                    .border_1()
                    .border_color(p.border)
                    .child(card),
            ),
    )
}

fn render_confirm_build(
    wb: &GhpkgWorkbench,
    plan: &ghpkg_core::BuildPlan,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let deps_text = if plan.missing_deps.is_empty() {
        "All dependencies are already installed.".to_owned()
    } else {
        plan.missing_deps.join(", ")
    };
    let conflicts_text = (!plan.conflicts.is_empty()).then(|| plan.conflicts.join(", "));
    let plan_clone = plan.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .text_color(p.text_primary)
                .child(format!("Confirm Build — {}", plan.repo_id)),
        )
        .when(plan.checksum_unverified, |el| {
            el.child(banner(
                p.warning_soft,
                p.warning,
                "Upstream checksum file not found — PKGBUILD uses SKIP verification.",
            ))
        })
        .when(plan.db_locked, |el| {
            el.child(banner(
                p.danger_soft,
                p.danger,
                "pacman db.lck is currently held; install will wait until released.",
            ))
        })
        .child(labeled_text(
            p,
            "Missing dependencies (installed via pacman -S --asdeps)",
            deps_text,
            p.text_muted,
        ))
        .when_some(conflicts_text, |el, text| {
            el.child(labeled_text(p, "Declared conflicts", text, p.warning))
        })
        .child(render_confirm_build_buttons(plan_clone, cx))
}

fn banner(bg: gpui_kit::Hsla, fg: gpui_kit::Hsla, text: &'static str) -> gpui_kit::Div {
    div()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(bg)
        .text_xs()
        .text_color(fg)
        .child(text)
}

fn labeled_text(
    p: &crate::theme::WorkbenchPalette,
    label: &'static str,
    value: String,
    label_color: gpui_kit::Hsla,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(label_color).child(label))
        .child(div().text_sm().text_color(p.text_primary).child(value))
}

fn render_confirm_build_buttons(
    plan: ghpkg_core::BuildPlan,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex()
        .justify_end()
        .gap(px(8.0))
        .child(
            Button::new("modal-build-cancel")
                .secondary()
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal = ActiveModal::None;
                    cx.notify();
                })),
        )
        .child(
            Button::new("modal-build-confirm")
                .primary()
                .label("Proceed with Build")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.modal = ActiveModal::None;
                    this.execute_build_plan(plan.clone(), cx);
                })),
        )
}

fn render_confirm_remove(
    wb: &GhpkgWorkbench,
    repo_id: &ghpkg_core::RepoId,
    installed_pkgname: Option<&str>,
    also_uninstall: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = wb.palette;
    let id = repo_id.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .text_color(p.text_primary)
                .child(format!("Remove {repo_id}?")),
        )
        .child(
            div()
                .text_sm()
                .text_color(p.text_secondary)
                .child("Removes this repository from your ghpkg registry."),
        )
        .when_some(installed_pkgname.map(str::to_owned), |el, pkgname| {
            el.child(
                Button::new("toggle-uninstall")
                    .small()
                    .with_variant(if also_uninstall {
                        gpui_kit::component::button::ButtonVariant::Danger
                    } else {
                        gpui_kit::component::button::ButtonVariant::Secondary
                    })
                    .label(format!(
                        "{} Also uninstall Arch package ({pkgname})",
                        if also_uninstall { "[x]" } else { "[ ]" }
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let ActiveModal::ConfirmRemove { also_uninstall, .. } = &mut this.modal {
                            *also_uninstall = !*also_uninstall;
                            cx.notify();
                        }
                    })),
            )
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    Button::new("modal-rm-cancel")
                        .secondary()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.modal = ActiveModal::None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("modal-rm-confirm")
                        .danger()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.modal = ActiveModal::None;
                            this.execute_remove(id.clone(), also_uninstall, cx);
                        })),
                ),
        )
}

fn render_custom_diff(
    wb: &GhpkgWorkbench,
    repo_id: &ghpkg_core::RepoId,
    unified_diff: &str,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = wb.palette;
    let id = repo_id.clone();

    let mut diff_box = div()
        .id("modal-diff-scroll")
        .w_full()
        .max_h(px(300.0))
        .overflow_y_scroll()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(p.bg_console)
        .flex()
        .flex_col()
        .gap(px(1.0));

    for line in unified_diff.lines() {
        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
            (p.diff_add_bg, p.success)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (p.diff_del_bg, p.danger)
        } else {
            (gpui_kit::transparent_black(), p.text_secondary)
        };
        diff_box = diff_box.child(div().bg(bg).text_xs().text_color(fg).child(line.to_owned()));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .text_color(p.text_primary)
                .child(format!("Custom PKGBUILD Protected — {repo_id}")),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text_secondary)
                .child("Regenerating would overwrite local edits. Overwriting saves PKGBUILD.bak."),
        )
        .child(diff_box)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    Button::new("modal-diff-keep")
                        .secondary()
                        .label("Keep Custom")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.modal = ActiveModal::None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("modal-diff-overwrite")
                        .danger()
                        .label("Overwrite (backup .bak)")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.modal = ActiveModal::None;
                            this.regenerate_pkgbuild(id.clone(), true, cx);
                        })),
                ),
        )
}

fn render_settings(
    wb: &GhpkgWorkbench,
    draft: &crate::state::SettingsDraft,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .text_color(p.text_primary)
                .child("Settings"),
        )
        .child(render_theme_selector(p, draft.theme, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(render_toggle_btn(
                    "cfg-tray",
                    "Keep tray running on close",
                    draft.close_to_tray,
                    cx,
                    |d| d.close_to_tray = !d.close_to_tray,
                ))
                .child(render_toggle_btn(
                    "cfg-notify",
                    "Notify on new updates",
                    draft.notify_on_update,
                    cx,
                    |d| d.notify_on_update = !d.notify_on_update,
                ))
                .child(render_toggle_btn(
                    "cfg-aur",
                    "Check AUR collisions during inspect",
                    draft.aur_collision_check,
                    cx,
                    |d| d.aur_collision_check = !d.aur_collision_check,
                )),
        )
        .child(input_field(
            p,
            "Auto-check interval (minutes, 15–1440)",
            &wb.settings_interval_input,
        ))
        .child(input_field(
            p,
            "Editor override (optional)",
            &wb.settings_editor_input,
        ))
        .child(input_field(
            p,
            "Terminal override (optional)",
            &wb.settings_terminal_input,
        ))
        .child(render_settings_actions(cx))
}

fn render_theme_selector(
    p: &crate::theme::WorkbenchPalette,
    current: ThemeMode,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let row = div().flex().gap(px(6.0)).children(
        [
            (ThemeMode::System, "System"),
            (ThemeMode::Dark, "Dark"),
            (ThemeMode::Light, "Light"),
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, (mode, label))| {
            Button::new(("theme-btn", idx))
                .small()
                .with_variant(if current == mode {
                    gpui_kit::component::button::ButtonVariant::Primary
                } else {
                    gpui_kit::component::button::ButtonVariant::Secondary
                })
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let ActiveModal::Settings(d) = &mut this.modal {
                        d.theme = mode;
                        cx.notify();
                    }
                }))
        }),
    );
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.text_muted).child("Theme"))
        .child(row)
}

fn input_field(
    p: &crate::theme::WorkbenchPalette,
    label: &'static str,
    state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(p.text_muted).child(label))
        .child(Input::new(state).small())
}

fn render_settings_actions(cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    div()
        .flex()
        .justify_end()
        .gap(px(8.0))
        .child(
            Button::new("settings-cancel")
                .secondary()
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal = ActiveModal::None;
                    cx.notify();
                })),
        )
        .child(
            Button::new("settings-save")
                .primary()
                .label("Save Settings")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.save_settings(window, cx);
                })),
        )
}

fn render_toggle_btn(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
    toggle: impl Fn(&mut crate::state::SettingsDraft) + 'static,
) -> Button {
    Button::new(id)
        .small()
        .with_variant(if enabled {
            gpui_kit::component::button::ButtonVariant::Primary
        } else {
            gpui_kit::component::button::ButtonVariant::Secondary
        })
        .label(format!("{} {label}", if enabled { "[x]" } else { "[ ]" }))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let ActiveModal::Settings(d) = &mut this.modal {
                toggle(d);
                cx.notify();
            }
        }))
}

fn render_confirm_close(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = wb.palette;
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .text_color(p.text_primary)
                .child("Build Job in Progress"),
        )
        .child(
            div()
                .text_sm()
                .text_color(p.text_secondary)
                .child("A build or pacman transaction is currently running. Keep the window open until it completes to avoid partial state."),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    Button::new("close-keep-open")
                        .primary()
                        .label("Keep Open")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.modal = ActiveModal::None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("close-force-exit")
                        .danger()
                        .label("Force Close")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.allow_force_close = true;
                            this.modal = ActiveModal::None;
                            window.remove_window();
                            cx.quit();
                        })),
                ),
        )
}
