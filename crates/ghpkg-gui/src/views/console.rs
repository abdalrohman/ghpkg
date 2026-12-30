//! Collapsible bottom Build Console drawer with phase stepper, safe cancel, and live logs.

use ghpkg_core::BuildPhase;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};

use crate::state::BuildJobStatus;
use crate::views::format::{launch_update_in_terminal, phase_label, phase_step_index};
use crate::workbench::GhpkgWorkbench;

const STEPPER_LABELS: [&str; 5] = ["Resolve", "Deps", "Build", "Install", "Sync"];

/// Renders either the collapsed status bar or the expanded Build Console drawer.
pub fn render_console(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> impl IntoElement {
    let p = wb.palette;

    if !wb.console.is_open {
        let status_summary = match &wb.console.status {
            BuildJobStatus::Idle => "Build Console — idle".to_owned(),
            BuildJobStatus::Running {
                active_repo, phase, ..
            } => format!("Building {active_repo}: {}", phase_label(phase)),
            BuildJobStatus::Finished { summary, .. } => summary.clone(),
        };
        return div()
            .w_full()
            .h(px(30.0))
            .px(px(12.0))
            .bg(p.bg_sidebar)
            .border_t_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(status_summary),
            )
            .child(
                Button::new("console-open-btn")
                    .ghost()
                    .small()
                    .label("Build Console (Ctrl+J)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.console.is_open = true;
                        cx.notify();
                    })),
            );
    }

    let header = render_header(wb, cx);
    let mut logs = div()
        .id("console-log-scroll")
        .flex_1()
        .w_full()
        .overflow_y_scroll()
        .p(px(10.0))
        .bg(p.bg_console)
        .flex()
        .flex_col()
        .gap(px(2.0));

    if wb.console.log_lines.is_empty() {
        logs = logs.child(
            div()
                .text_xs()
                .text_color(rgb(0x0064_748B))
                .child("No build output yet."),
        );
    } else {
        for line in &wb.console.log_lines {
            let color = if line.starts_with("===") {
                rgb(0x0038_BDF8)
            } else if line.contains("error") || line.contains("ERROR") || line.contains("FAILED") {
                rgb(0x00F8_7171)
            } else if line.contains("warning") || line.contains("WARNING") {
                rgb(0x00FB_BF24)
            } else {
                rgb(0x00CB_D5E1)
            };
            logs = logs.child(div().text_xs().text_color(color).child(line.clone()));
        }
    }

    div()
        .w_full()
        .h(px(210.0))
        .border_t_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .child(header)
        .child(logs)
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

    let stepper = render_stepper(&p, active_phase);

    div()
        .w_full()
        .h(px(36.0))
        .px(px(12.0))
        .bg(p.bg_sidebar)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(render_header_left(&p, title, stepper, queue_count))
        .child(render_header_actions(
            target_repo,
            term_override,
            is_busy,
            can_cancel,
            cx,
        ))
}

fn render_header_left(
    p: &crate::theme::WorkbenchPalette,
    title: String,
    stepper: gpui_kit::Div,
    queue_count: usize,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(div().text_xs().text_color(p.text_primary).child(title))
        .child(stepper)
        .when(queue_count > 0, |el| {
            el.child(
                div()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(p.accent_soft)
                    .text_xs()
                    .text_color(p.accent_bright)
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
        .when_some(target_repo, |el, repo| {
            el.child(
                Button::new("console-open-term")
                    .ghost()
                    .small()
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
                .label("Hide")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.console.is_open = false;
                    cx.notify();
                })),
        )
}

fn render_stepper(
    p: &crate::theme::WorkbenchPalette,
    active_phase: Option<&BuildPhase>,
) -> gpui_kit::Div {
    let active_idx = active_phase.and_then(phase_step_index);
    let mut row = div().flex().items_center().gap(px(4.0));
    for (idx, label) in STEPPER_LABELS.iter().enumerate() {
        let color = match active_idx {
            Some(cur) if idx < cur => p.success,
            Some(cur) if idx == cur => p.accent_bright,
            _ => p.text_muted,
        };
        row = row.child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(if active_idx == Some(idx) {
                    p.accent_soft
                } else {
                    gpui_kit::transparent_black()
                })
                .text_xs()
                .text_color(color)
                .child(*label),
        );
    }
    row
}
