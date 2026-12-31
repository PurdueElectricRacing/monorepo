use crate::ui;

pub const GRADIENT_BINS: usize = 16;

const COLORBAR_STEPS: usize = 24;
const COLORBAR_WIDTH: f32 = 96.0;
const COLORBAR_HEIGHT: f32 = 8.0;
const BADGE_BG_ALPHA: f32 = 0.90;
const MIN_COLOR_SPAN: f64 = 1e-9;

/// Finite, ordered scalar range (`min <= max`) backing color-mapped plots and legends.
#[derive(Clone, Copy, Debug)]
pub struct ColorRange {
    min: f64,
    max: f64,
}

impl ColorRange {
    pub fn from_values(values: impl IntoIterator<Item = f64>) -> Option<Self> {
        let (min, max) = values
            .into_iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        (min.is_finite() && max.is_finite()).then_some(Self { min, max })
    }

    pub fn bin_index(self, value: f64) -> usize {
        let span = (self.max - self.min).abs().max(MIN_COLOR_SPAN);
        let norm = ((value - self.min) / span).clamp(0.0, 1.0);
        ((norm * (GRADIENT_BINS - 1) as f64).round() as usize).min(GRADIENT_BINS - 1)
    }

    pub fn bin_color(self, value: f64) -> egui::Color32 {
        scalar_to_color(self.bin_index(value) as f32 / (GRADIENT_BINS - 1) as f32)
    }
}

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
    range: ColorRange,
    unit: &str,
    palette: &ui::theme::Palette,
) {
    if frame.width() < COLORBAR_WIDTH + 32.0 || frame.height() < 48.0 {
        return;
    }
    let painter = ui.painter_at(frame);
    let label = if unit.is_empty() {
        format!("{:.2} .. {:.2}", range.min, range.max)
    } else {
        format!("{:.2} .. {:.2} {unit}", range.min, range.max)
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
