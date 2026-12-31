pub mod overlay;
pub mod signal_picker;
pub mod theme;
pub mod timeline_bar;
pub mod top_bar;

const WHEEL_ZOOM_SENSITIVITY: f64 = 0.004;
const PINCH_ZOOM_EPSILON: f32 = 1e-3;
const MIN_PINCH_ZOOM_SCALE: f64 = 0.25;
const MAX_PINCH_ZOOM_SCALE: f64 = 4.0;

/// Convert a frame's wheel scroll or pinch delta into a span multiplier (`< 1` zooms in).
pub fn zoom_scale(scroll_y: f32, zoom_delta: f32) -> Option<f64> {
    if (zoom_delta - 1.0).abs() > PINCH_ZOOM_EPSILON {
        Some((1.0 / f64::from(zoom_delta)).clamp(MIN_PINCH_ZOOM_SCALE, MAX_PINCH_ZOOM_SCALE))
    } else if scroll_y != 0.0 {
        Some((-f64::from(scroll_y) * WHEEL_ZOOM_SENSITIVITY).exp())
    } else {
        None
    }
}

/// Sum unsmoothed scroll deltas from this frame's wheel events so discrete
/// ticks apply once instead of compounding across egui's smoothing frames.
pub fn raw_scroll_delta(ctx: &egui::Context) -> egui::Vec2 {
    let line_scroll_speed = ctx.options(|opt| opt.input_options.line_scroll_speed);
    ctx.input(|input| {
        let mut total = egui::Vec2::ZERO;
        for event in &input.events {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                ..
            } = event
            {
                let scaled = match unit {
                    egui::MouseWheelUnit::Point => *delta,
                    egui::MouseWheelUnit::Line => *delta * line_scroll_speed,
                    egui::MouseWheelUnit::Page => *delta * input.content_rect().height(),
                };
                total += scaled;
            }
        }
        total
    })
}
