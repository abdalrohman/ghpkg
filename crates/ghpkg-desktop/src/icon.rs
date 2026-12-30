//! Pure-Rust `24×24` big-endian ARGB32 **Arch Prism Forge** symbolic tray icon rasterizer.
//!
//! Compositing status and update badges directly into `IconPixmap` avoids Waybar
//! `OverlayIconPixmap` quirks and requires zero external image dependencies.

use crate::TrayVisualState;

/// Pixel dimension of the square symbolic tray pixmap.
pub const TRAY_ICON_SIZE: usize = 24;

/// Renders a `24×24` ARGB32 big-endian (`[A, R, G, B]`) pixmap for `state`.
pub fn render_tray_pixmap(state: TrayVisualState) -> Vec<u8> {
    let mut canvas = vec![0_u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4];
    let fg = [255_u8, 241, 245, 249];

    // Outer hexagonal prism silhouette (Arch Prism Forge)
    draw_line(&mut canvas, 12.0, 3.0, 20.0, 7.5, 1.5, fg);
    draw_line(&mut canvas, 20.0, 7.5, 20.0, 16.5, 1.5, fg);
    draw_line(&mut canvas, 20.0, 16.5, 12.0, 21.0, 1.5, fg);
    draw_line(&mut canvas, 12.0, 21.0, 4.0, 16.5, 1.5, fg);
    draw_line(&mut canvas, 4.0, 16.5, 4.0, 7.5, 1.5, fg);
    draw_line(&mut canvas, 4.0, 7.5, 12.0, 3.0, 1.5, fg);

    // Inner prism ribs + Arch-peak chevron
    draw_line(&mut canvas, 4.5, 7.8, 12.0, 12.0, 1.3, fg);
    draw_line(&mut canvas, 19.5, 7.8, 12.0, 12.0, 1.3, fg);
    draw_line(&mut canvas, 12.0, 12.0, 12.0, 20.5, 1.3, fg);
    draw_line(&mut canvas, 9.2, 8.6, 12.0, 6.4, 1.3, fg);
    draw_line(&mut canvas, 12.0, 6.4, 14.8, 8.6, 1.3, fg);

    match state {
        TrayVisualState::Idle => {}
        TrayVisualState::Checking => {
            // Sky Pulse dot at top-right indicating active refresh
            draw_filled_circle(&mut canvas, 18.5, 5.5, 4.6, [255, 15, 23, 42]);
            draw_filled_circle(&mut canvas, 18.5, 5.5, 3.5, [255, 56, 189, 248]);
        }
        TrayVisualState::UpdatesAvailable { .. } => {
            // Amber badge cutout composited directly into IconPixmap
            draw_filled_circle(&mut canvas, 18.5, 5.5, 4.9, [255, 15, 23, 42]);
            draw_filled_circle(&mut canvas, 18.5, 5.5, 3.8, [255, 245, 158, 11]);
        }
        TrayVisualState::Error => {
            // Crimson error badge at bottom-right
            draw_filled_circle(&mut canvas, 18.5, 18.5, 4.9, [255, 15, 23, 42]);
            draw_filled_circle(&mut canvas, 18.5, 18.5, 3.8, [255, 239, 68, 68]);
        }
    }

    canvas
}

fn draw_line(
    canvas: &mut [u8],
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: [u8; 4],
) {
    let half = thickness * 0.5;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;

    for py in 0..TRAY_ICON_SIZE {
        for px in 0..TRAY_ICON_SIZE {
            let x = f32::from(u8::try_from(px).unwrap_or(0)) + 0.5;
            let y = f32::from(u8::try_from(py).unwrap_or(0)) + 0.5;
            let t = if len_sq > 0.0 {
                ((x - x0) * dx + (y - y0) * dy) / len_sq
            } else {
                0.0
            }
            .clamp(0.0, 1.0);
            let proj_x = x0 + t * dx;
            let proj_y = y0 + t * dy;
            let dist = (x - proj_x).hypot(y - proj_y);
            if dist <= half + 0.6 {
                let cov = (half + 0.6 - dist).clamp(0.0, 1.0);
                blend_pixel(canvas, px, py, color, cov);
            }
        }
    }
}

fn draw_filled_circle(canvas: &mut [u8], cx: f32, cy: f32, radius: f32, color: [u8; 4]) {
    for py in 0..TRAY_ICON_SIZE {
        for px in 0..TRAY_ICON_SIZE {
            let x = f32::from(u8::try_from(px).unwrap_or(0)) + 0.5;
            let y = f32::from(u8::try_from(py).unwrap_or(0)) + 0.5;
            let dist = (x - cx).hypot(y - cy);
            if dist <= radius + 0.5 {
                let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
                blend_pixel(canvas, px, py, color, cov);
            }
        }
    }
}

fn blend_pixel(canvas: &mut [u8], x: usize, y: usize, src: [u8; 4], coverage: f32) {
    let idx = (y * TRAY_ICON_SIZE + x) * 4;
    let src_a = (f32::from(src[0]) / 255.0) * coverage;
    let dst_a = f32::from(canvas[idx]) / 255.0;
    let out_a = src_a + dst_a * (1.0 - src_a);
    if out_a <= 0.0 {
        return;
    }

    for c in 1..4 {
        let src_c = f32::from(src[c]);
        let dst_c = f32::from(canvas[idx + c]);
        let out_c = (src_c * src_a + dst_c * dst_a * (1.0 - src_a)) / out_a;
        canvas[idx + c] = float_to_u8(out_c);
    }
    canvas[idx] = float_to_u8(out_a * 255.0);
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn float_to_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_distinct_non_empty_argb32_pixmaps_per_state() {
        let idle = render_tray_pixmap(TrayVisualState::Idle);
        let checking = render_tray_pixmap(TrayVisualState::Checking);
        let updates = render_tray_pixmap(TrayVisualState::UpdatesAvailable { count: 2 });
        let err = render_tray_pixmap(TrayVisualState::Error);

        let expected_len = TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4;
        assert_eq!(idle.len(), expected_len);
        assert_eq!(checking.len(), expected_len);
        assert_eq!(updates.len(), expected_len);
        assert_eq!(err.len(), expected_len);

        assert!(idle.iter().step_by(4).any(|&a| a > 0));
        assert_ne!(idle, checking);
        assert_ne!(idle, updates);
        assert_ne!(idle, err);
        assert_ne!(updates, err);
    }
}
