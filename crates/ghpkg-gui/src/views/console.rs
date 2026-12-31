//! Collapsible and resizable Build Console drawer with icon-enhanced 5-step phase stepper.

use ghpkg_core::BuildPhase;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};

use crate::assets::ui_icon;
use crate::state::BuildJobStatus;
use crate::theme::WorkbenchPalette;
use crate::views::format::{launch_update_in_terminal, phase_label, phase_step_index};
use crate::workbench::GhpkgWorkbench;

const STEPPER_ITEMS: [(IconName, &str); 5] = [
    (IconName::Search, "Resolve"),
    (IconName::Layers, "Deps"),
    (IconName::Wrench, "Build"),
    (IconName::Download, "Install"),
    (IconName::Check, "Sync"),
];

/// Renders the compact 34px bottom status bar when the Build Console drawer is collapsed.
pub fn render_console_collapsed(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = wb.palette;
    let status_summary = match &wb.console.status {
        BuildJobStatus::Idle => "Build Console — idle".to_owned(),
        BuildJobStatus::Running {
            active_repo, phase, ..
        } => format!("Building {active_repo}: {}", phase_label(phase)),
        BuildJobStatus::Finished { summary, .. } => summary.clone(),
    };

    div()
        .w_full()
        .h(px(34.0))
        .flex_shrink_0()
        .px(px(12.0))
        .bg(p.bg_rail)
        .border_t_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(ui_icon(IconName::SquareTerminal, 14.0, p.accent))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(status_summary),
                ),
        )
        .child(
            Button::new("console-open-btn")
                .ghost()
                .small()
                .icon(Icon::new(IconName::ChevronUp))
                .label("Build Console (Ctrl+J)")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.console.is_open = true;
                    cx.notify();
                })),
        )
}

/// Renders the expanded Build Console filling its resizable bottom panel slot.
pub fn render_console_expanded(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = wb.palette;
    let header = render_header(wb, cx);
    let logs = render_log_viewport(wb, &p);

    div()
        .w_full()
        .h_full()
        .bg(p.bg_console)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(logs)
}

fn render_log_viewport(
    wb: &GhpkgWorkbench,
    p: &WorkbenchPalette,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let mut logs = div()
        .id("console-log-scroll")
        .flex_1()
        .w_full()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(12.0))
        .py(px(8.0))
        .bg(p.bg_console)
        .flex()
        .flex_col()
        .gap(px(3.0));

    if wb.console.log_lines.is_empty() {
        return logs.child(
            div()
                .text_xs()
                .text_color(rgb(0x0064_748B))
                .child("No build output yet. Drag the divider above to resize this panel."),
        );
    }
    for line in &wb.console.log_lines {
        let color: gpui_kit::Hsla = if line.starts_with("===") || line.starts_with("[build]") {
            rgb(0x007B_D0FF).into()
        } else if line.contains("error") || line.contains("ERROR") || line.contains("FAILED") {
            rgb(0x00FF_B4AB).into()
        } else if line.contains("warning") || line.contains("WARNING") || line.starts_with("[next]")
        {
            rgb(0x00FF_B960).into()
        } else if line.starts_with("[sha256]") || line.contains("Passed") {
            rgb(0x004E_DEA3).into()
        } else {
            p.text_console
        };
        logs = logs.child(div().text_xs().text_color(color).child(line.clone()));
    }
    logs
}

fn render_header(wb: &GhpkgWorkbench, cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    let p = wb.palette;
    let can_cancel = wb.console.can_cancel();
    let is_busy = wb.console.is_busy();
    let term_override = wb.config.terminal.clone();

    let (title, active_phase, queue_count, target_repo) = match &wb.console.status {
        BuildJobStatus::Idle => (
            "Build Console".to_owned(),
            None,
            0,
            wb.selected_repo.clone(),
        ),
        BuildJobStatus::Running {
            active_repo,
            phase,
            queue,
        } => (
            format!("{active_repo} — {}", phase_label(phase)),
            Some(phase),
            queue.len(),
            Some(active_repo.clone()),
        ),
        BuildJobStatus::Finished {
            repo_id,
            succeeded,
            summary,
        } => (
            format!(
                "{} {} — {summary}",
                if *succeeded { "✓" } else { "✗" },
                repo_id
            ),
            None,
            0,
            Some(repo_id.clone()),
        ),
    };

    div()
        .w_full()
        .h(px(36.0))
        .flex_shrink_0()
        .px(px(12.0))
        .bg(p.bg_rail)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(render_header_left(&p, title, active_phase, queue_count))
        .child(render_header_actions(
            target_repo,
            term_override,
            is_busy,
            can_cancel,
            cx,
        ))
}

fn render_header_left(
    p: &WorkbenchPalette,
    title: String,
    active_phase: Option<&BuildPhase>,
    queue_count: usize,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .min_w_0()
        .child(ui_icon(IconName::SquareTerminal, 14.0, p.accent))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(p.text_primary)
                .truncate()
                .child(title),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(p.bg_input)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .text_color(p.text_muted)
                .child("Ctrl+J"),
        )
        .child(render_stepper(p, active_phase))
        .when(queue_count > 0, |el| {
            el.child(
                div()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(99.0))
                    .bg(p.accent_soft)
                    .text_xs()
                    .text_color(p.accent_ink)
                    .child(format!("+{queue_count} queued")),
            )
        })
}

fn render_header_actions(
    target_repo: Option<ghpkg_core::RepoId>,
    term_override: Option<String>,
    is_busy: bool,
    can_cancel: bool,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .when_some(target_repo, |el, repo| {
            el.child(
                Button::new("console-open-term")
                    .secondary()
                    .small()
                    .icon(Icon::new(IconName::SquareTerminal))
                    .label("Open in $TERMINAL")
                    .on_click(move |_, _, _| {
                        launch_update_in_terminal(&repo, term_override.as_deref());
                    }),
            )
        })
        .when(is_busy, |el| {
            el.child(
                Button::new("console-cancel")
                    .danger()
                    .small()
                    .icon(Icon::new(IconName::CircleX))
                    .disabled(!can_cancel)
                    .label("Cancel")
                    .tooltip(if can_cancel {
                        "Cancel active unprivileged build phase"
                    } else {
                        "Cannot interrupt an active root pacman transaction"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel_active_build(cx);
                    })),
            )
        })
        .child(
            Button::new("console-collapse")
                .ghost()
                .small()
                .icon(Icon::new(IconName::ChevronDown))
                .tooltip("Collapse Build Console (Ctrl+J)")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.console.is_open = false;
                    cx.notify();
                })),
        )
}

fn render_stepper(p: &WorkbenchPalette, active_phase: Option<&BuildPhase>) -> gpui_kit::Div {
    let active_idx = active_phase.and_then(phase_step_index);
    let mut row = div().flex().items_center().gap(px(4.0));
    for (idx, (icon, label)) in STEPPER_ITEMS.into_iter().enumerate() {
        let (bg, fg, border_col) = match active_idx {
            Some(cur) if idx < cur => (p.success_soft, p.success, p.success),
            Some(cur) if idx == cur => (p.accent_soft, p.accent_ink, p.accent),
            _ => (p.bg_input, p.text_muted, p.border),
        };
        row = row.child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(bg)
                .border_1()
                .border_color(border_col)
                .flex()
                .items_center()
                .gap(px(3.0))
                .text_xs()
                .text_color(fg)
                .child(ui_icon(icon, 11.0, fg))
                .child(label),
        );
    }
    row
}
