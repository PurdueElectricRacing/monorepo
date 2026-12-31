use crate::ui;

pub const GRADIENT_BINS: usize = 16;

const COLORBAR_STEPS: usize = 24;
const COLORBAR_WIDTH: f32 = 96.0;
const COLORBAR_HEIGHT: f32 = 8.0;
const BADGE_BG_ALPHA: f32 = 0.90;

/// Smooth Blue -> Cyan -> Green -> Yellow -> Red gradient for normalized values in 0..=1.
pub fn scalar_to_color(t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let (r, g, b) = if t < 0.25 {
        let u = t / 0.25;
        (40.0 * (1.0 - u), 110.0 + 130.0 * u, 245.0)
    } else if t < 0.5 {
        let u = (t - 0.25) / 0.25;
        (40.0 * u, 240.0, 245.0 * (1.0 - u) + 80.0 * u)
    } else if t < 0.75 {
        let u = (t - 0.5) / 0.25;
        (40.0 + 215.0 * u, 240.0 - 25.0 * u, 80.0 * (1.0 - u))
    } else {
        let u = (t - 0.75) / 0.25;
        (255.0, 215.0 * (1.0 - u) + 55.0 * u, 50.0 * u)
    };
    egui::Color32::from_rgb(r as u8, g as u8, b as u8)
}

pub fn draw_colorbar(
    ui: &egui::Ui,
    frame: egui::Rect,
    min_val: f64,
    max_val: f64,
    unit: &str,
    palette: &ui::theme::Palette,
) {
    if frame.width() < COLORBAR_WIDTH + 32.0 || frame.height() < 48.0 {
        return;
    }
    let painter = ui.painter_at(frame);
    let label = if unit.is_empty() {
        format!("{min_val:.2} .. {max_val:.2}")
    } else {
        format!("{min_val:.2} .. {max_val:.2} {unit}")
    };
    let galley = painter.layout_no_wrap(label, egui::FontId::monospace(10.0), palette.axis_text);
    let pad = egui::vec2(6.0, 4.0);
    let content_w = COLORBAR_WIDTH.max(galley.size().x);
    let box_size = egui::vec2(
        content_w + pad.x * 2.0,
        COLORBAR_HEIGHT + galley.size().y + pad.y * 2.0 + 3.0,
    );
    let rect = egui::Rect::from_min_size(
        egui::pos2(frame.right() - box_size.x - 8.0, frame.top() + 8.0),
        box_size,
    );
    painter.rect(
        rect,
        4.0,
        palette.panel_bg.gamma_multiply(BADGE_BG_ALPHA),
        egui::Stroke::new(1.0_f32, palette.grid_line),
        egui::StrokeKind::Inside,
    );

    let bar_left = rect.left() + pad.x;
    let bar_top = rect.top() + pad.y;
    let step_w = content_w / COLORBAR_STEPS as f32;
    for i in 0..COLORBAR_STEPS {
        let t = i as f32 / (COLORBAR_STEPS - 1) as f32;
        let seg = egui::Rect::from_min_size(
            egui::pos2(bar_left + i as f32 * step_w, bar_top),
            egui::vec2(step_w + 0.5, COLORBAR_HEIGHT),
        );
        painter.rect_filled(seg, 0.0, scalar_to_color(t));
    }

    painter.galley(
        egui::pos2(bar_left, bar_top + COLORBAR_HEIGHT + 3.0),
        galley,
        palette.axis_text,
    );
}
