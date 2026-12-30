pub mod overlay;
pub mod signal_picker;
pub mod theme;
pub mod timeline_bar;
pub mod top_bar;

/// Sum unsmoothed scroll deltas from this frame's wheel events so discrete
/// ticks apply once instead of compounding across egui's smoothing frames.
pub(crate) fn raw_scroll_delta(ctx: &egui::Context) -> egui::Vec2 {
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
