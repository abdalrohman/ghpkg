//! Inline Omni-Bar repository inspection popover renderer.

use ghpkg_core::{ChecksumTrust, RepoId, RepoInspection, TrackingMode};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, ParentElement as _, Styled as _, div, px};

use crate::assets::ui_icon;
use crate::state::OmniBarMode;
use crate::theme::WorkbenchPalette;
use crate::views::format::{checksum_label, format_badge, format_icon, mode_label};
use crate::workbench::GhpkgWorkbench;

/// Renders the inline inspection popover beneath the Omni-Bar when active.
pub fn render_omni_popover(
    wb: &GhpkgWorkbench,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> Option<gpui_kit::Div> {
    if !wb.omni.is_popover_open() {
        return None;
    }
    let p = &wb.palette;
    let body = match &wb.omni {
        OmniBarMode::Filter { .. } => return None,
        OmniBarMode::InspectReady { repo_id } => render_pop_ready(p, repo_id, cx),
        OmniBarMode::Inspecting { repo_id } => render_pop_loading(p, repo_id),
        OmniBarMode::InspectError { repo_id, message } => render_pop_error(p, repo_id, message, cx),
        OmniBarMode::InspectResult {
            inspection,
            selected_candidate_id,
            mode_override,
        } => render_inspection_result(
            wb,
            inspection,
            selected_candidate_id.as_deref(),
            *mode_override,
            cx,
        ),
    };

    Some(
        div()
            .w_full()
            .px(px(16.0))
            .py(px(10.0))
            .bg(p.bg_elevated)
            .border_b_1()
            .border_color(p.accent)
            .child(body),
    )
}

fn render_pop_ready(
    p: &WorkbenchPalette,
    repo_id: &RepoId,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let id = repo_id.clone();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(ui_icon(IconName::Sparkles, 16.0, p.accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .text_color(p.text_primary)
                                .child(format!("Ready to inspect {repo_id}")),
                        )
                        .child(div().text_xs().text_color(p.text_muted).child(
                            "Press Enter or click Inspect to rank release assets and build systems.",
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .child(
                    Button::new("pop-dismiss")
                        .ghost()
                        .small()
                        .label("Esc")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_omni(window, cx);
                        })),
                )
                .child(
                    Button::new("pop-inspect")
                        .primary()
                        .small()
                        .icon(Icon::new(IconName::Search))
                        .label("Inspect Repository")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.trigger_omni_inspect(id.clone(), window, cx);
                        })),
                ),
        )
}

fn render_pop_loading(p: &WorkbenchPalette, repo_id: &RepoId) -> gpui_kit::Div {
    div()
        .py(px(8.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(ui_icon(IconName::RefreshCw, 15.0, p.accent))
        .child(div().text_sm().text_color(p.accent).child(format!(
            "Inspecting {repo_id} on GitHub, pacman, and AUR..."
        )))
}

fn render_pop_error(
    p: &WorkbenchPalette,
    repo_id: &RepoId,
    message: &str,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(ui_icon(IconName::TriangleAlert, 16.0, p.danger))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .text_color(p.danger)
                                .child(format!("Failed to inspect {repo_id}")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(message.to_owned()),
                        ),
                ),
        )
        .child(
            Button::new("pop-err-close")
                .secondary()
                .small()
                .label("Close")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.dismiss_omni(window, cx);
                })),
        )
}

fn render_inspection_result(
    wb: &GhpkgWorkbench,
    inspection: &RepoInspection,
    selected_id: Option<&str>,
    mode_override: TrackingMode,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let p = &wb.palette;
    let collisions = collect_collisions(inspection);
    let candidate_row = render_candidate_chips(inspection, selected_id, cx);

    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(render_result_header(p, inspection, mode_override, cx))
        .when(!collisions.is_empty(), |el| {
            el.child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(p.warning_soft)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(p.warning)
                    .child(ui_icon(IconName::TriangleAlert, 13.0, p.warning))
                    .child(format!("Package notice — {}", collisions.join(" · "))),
            )
        })
        .child(candidate_row)
        .child(render_result_actions(cx))
}

fn collect_collisions(inspection: &RepoInspection) -> Vec<String> {
    let mut collisions = Vec::new();
    if let Some(off) = &inspection.official_match {
        collisions.push(format!(
            "Official repo: {}/{} {}",
            off.repository, off.name, off.version
        ));
    }
    if let Some(aur) = &inspection.aur_match {
        collisions.push(format!("AUR: {} {}", aur.name, aur.version));
    }
    collisions
}

fn render_candidate_chips(
    inspection: &RepoInspection,
    selected_id: Option<&str>,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let mut row = div().flex().flex_wrap().gap(px(6.0));
    for (idx, cand) in inspection.candidates.iter().take(6).enumerate() {
        let is_selected = selected_id == Some(cand.id.as_str());
        let is_verified = matches!(cand.checksum, ChecksumTrust::Verified { .. });
        let cand_id = cand.id.clone();
        row = row.child(
            Button::new(("cand-chip", idx))
                .small()
                .icon(Icon::new(format_icon(cand.format)))
                .with_variant(if is_selected {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .label(format!(
                    "{} · {}{}",
                    format_badge(cand.format),
                    if is_verified { "SHA256" } else { "SKIP" },
                    if idx == 0 { " ★" } else { "" }
                ))
                .tooltip(format!(
                    "{} — {}",
                    cand.label,
                    checksum_label(&cand.checksum)
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_omni_candidate(cand_id.clone(), cx);
                })),
        );
    }
    row
}

fn render_result_header(
    p: &WorkbenchPalette,
    inspection: &RepoInspection,
    mode_override: TrackingMode,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let repo_id = inspection.repo_info.id.clone();
    let desc = if inspection.repo_info.description.is_empty() {
        "No repository description".to_owned()
    } else {
        inspection.repo_info.description.clone()
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(ui_icon(IconName::Package, 15.0, p.accent))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(p.text_primary)
                                .child(repo_id.to_string()),
                        )
                        .when_some(inspection.latest_version.clone(), |el, ver| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.accent_soft)
                                    .text_xs()
                                    .text_color(p.accent_ink)
                                    .child(ver),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(format!("★ {}", inspection.repo_info.stars)),
                        ),
                )
                .child(div().text_xs().text_color(p.text_secondary).child(desc)),
        )
        .child(render_mode_buttons(repo_id, mode_override, cx))
}

fn render_mode_buttons(
    repo_id: RepoId,
    mode_override: TrackingMode,
    cx: &mut Context<'_, GhpkgWorkbench>,
) -> gpui_kit::Div {
    let git_id = repo_id.clone();
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            Button::new("mode-toggle-release")
                .small()
                .icon(Icon::new(IconName::Tag))
                .with_variant(if mode_override == TrackingMode::Release {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .label(mode_label(TrackingMode::Release))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.reinspect_omni_mode(repo_id.clone(), TrackingMode::Release, window, cx);
                })),
        )
        .child(
            Button::new("mode-toggle-git")
                .small()
                .icon(Icon::new(IconName::GitBranch))
                .with_variant(if mode_override == TrackingMode::GitCommit {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .label(mode_label(TrackingMode::GitCommit))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.reinspect_omni_mode(git_id.clone(), TrackingMode::GitCommit, window, cx);
                })),
        )
        .child(
            Button::new("pop-close")
                .ghost()
                .small()
                .label("Close")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.dismiss_omni(window, cx);
                })),
        )
}

fn render_result_actions(cx: &mut Context<'_, GhpkgWorkbench>) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .child(
            Button::new("omni-track-only")
                .secondary()
                .small()
                .icon(Icon::new(IconName::FileCode))
                .label("Generate PKGBUILD")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.track_from_omni(false, window, cx);
                })),
        )
        .child(
            Button::new("omni-build-install")
                .primary()
                .small()
                .icon(Icon::new(IconName::Download))
                .label("Build & Install")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.track_from_omni(true, window, cx);
                })),
        )
}
