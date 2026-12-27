pub const MIN_VIEWPORT_SPAN_MS: i64 = 1_000;
const HANDLE_HIT_PX: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    ResizeLeft,
    ResizeRight,
    PanWindow,
    ScrubPlayhead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveDrag {
    pub kind: DragKind,
    pub anchor_utc_ms: i64,
    pub initial_start_utc_ms: i64,
    pub initial_end_utc_ms: i64,
}

/// Ephemeral pointer drag state kept out of UndoSnapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimelineBarState {
    pub active_drag: Option<ActiveDrag>,
    pub drag_preview: Option<(i64, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineProjection {
    pub rect: egui::Rect,
    pub day_min_ms: i64,
    pub day_max_ms: i64,
}

impl TimelineProjection {
    pub fn new(rect: egui::Rect, day_min_ms: i64, day_max_ms: i64) -> Self {
        let hi = day_max_ms.max(day_min_ms + MIN_VIEWPORT_SPAN_MS);
        Self {
            rect,
            day_min_ms,
            day_max_ms: hi,
        }
    }

    pub fn span_ms(self) -> i64 {
        (self.day_max_ms - self.day_min_ms).max(MIN_VIEWPORT_SPAN_MS)
    }

    pub fn time_to_x(self, utc_ms: i64) -> f32 {
        let width = self.rect.width().max(1.0);
        let ratio = (utc_ms - self.day_min_ms) as f64 / self.span_ms() as f64;
        self.rect.left() + (ratio.clamp(0.0, 1.0) as f32) * width
    }

    pub fn x_to_time(self, x: f32) -> i64 {
        let width = self.rect.width().max(1.0);
        let ratio = f64::from(((x - self.rect.left()) / width).clamp(0.0, 1.0));
        let offset = (ratio * self.span_ms() as f64).round() as i64;
        (self.day_min_ms + offset).clamp(self.day_min_ms, self.day_max_ms)
    }
}

pub fn hit_test_track(
    projection: TimelineProjection,
    pointer_x: f32,
    viewport_start_ms: i64,
    viewport_end_ms: i64,
) -> DragKind {
    let left_x = projection.time_to_x(viewport_start_ms);
    let right_x = projection.time_to_x(viewport_end_ms);
    let dist_left = (pointer_x - left_x).abs();
    let dist_right = (pointer_x - right_x).abs();

    if dist_left <= HANDLE_HIT_PX && dist_left <= dist_right {
        DragKind::ResizeLeft
    } else if dist_right <= HANDLE_HIT_PX {
        DragKind::ResizeRight
    } else if pointer_x > left_x && pointer_x < right_x {
        DragKind::PanWindow
    } else {
        DragKind::ScrubPlayhead
    }
}

pub fn compute_drag_range(
    drag: ActiveDrag,
    pointer_utc_ms: i64,
    day_min_ms: i64,
    day_max_ms: i64,
) -> (i64, i64) {
    let max_end = day_max_ms.max(day_min_ms + MIN_VIEWPORT_SPAN_MS);
    match drag.kind {
        DragKind::ResizeLeft => {
            let max_start = (drag.initial_end_utc_ms - MIN_VIEWPORT_SPAN_MS).max(day_min_ms);
            let new_start = pointer_utc_ms.clamp(day_min_ms, max_start);
            (new_start, drag.initial_end_utc_ms.clamp(new_start, max_end))
        }
        DragKind::ResizeRight => {
            let min_end = (drag.initial_start_utc_ms + MIN_VIEWPORT_SPAN_MS).min(max_end);
            let new_end = pointer_utc_ms.clamp(min_end, max_end);
            (drag.initial_start_utc_ms.clamp(day_min_ms, new_end), new_end)
        }
        DragKind::PanWindow => {
            let span = (drag.initial_end_utc_ms - drag.initial_start_utc_ms)
                .clamp(MIN_VIEWPORT_SPAN_MS, max_end - day_min_ms);
            let delta = pointer_utc_ms - drag.anchor_utc_ms;
            let max_start = (max_end - span).max(day_min_ms);
            let new_start = (drag.initial_start_utc_ms + delta).clamp(day_min_ms, max_start);
            (new_start, new_start + span)
        }
        DragKind::ScrubPlayhead => (drag.initial_start_utc_ms, drag.initial_end_utc_ms),
    }
}

pub fn zoom_viewport_around(
    start_utc_ms: i64,
    end_utc_ms: i64,
    anchor_utc_ms: i64,
    scale: f64,
    day_min_ms: i64,
    day_max_ms: i64,
) -> (i64, i64) {
    let max_end = day_max_ms.max(day_min_ms + MIN_VIEWPORT_SPAN_MS);
    let day_span = max_end - day_min_ms;
    let current_span = (end_utc_ms - start_utc_ms).clamp(MIN_VIEWPORT_SPAN_MS, day_span);
    let target_span = ((current_span as f64) * scale)
        .round()
        .clamp(MIN_VIEWPORT_SPAN_MS as f64, day_span as f64) as i64;

    let anchor_ratio = ((anchor_utc_ms - start_utc_ms) as f64 / current_span as f64).clamp(0.0, 1.0);
    let ideal_start = anchor_utc_ms - ((target_span as f64) * anchor_ratio).round() as i64;
    let max_start = (max_end - target_span).max(day_min_ms);
    let new_start = ideal_start.clamp(day_min_ms, max_start);
    (new_start, new_start + target_span)
}

pub fn format_utc_hms_ms(utc_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(utc_ms)
        .map(|dt| dt.format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "--:--:--.---".to_owned())
}

pub fn format_span_label(span_ms: i64) -> String {
    let ms = span_ms.max(0);
    if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1_000.0)
    } else if ms < 3_600_000 {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1_000;
        if secs == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {secs:02}s")
        }
    } else {
        let hours = ms / 3_600_000;
        let mins = (ms % 3_600_000) / 60_000;
        format!("{hours}h {mins:02}m")
    }
}

#[cfg(test)]
mod tests {
    use crate::ui;

    #[test]
    fn projection_round_trips_and_clamps() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 0.0), egui::vec2(200.0, 34.0));
        let proj = ui::timeline_bar::TimelineProjection::new(rect, 10_000, 110_000);

        let mid_x = proj.time_to_x(60_000);
        assert!((mid_x - 110.0).abs() < 0.01);
        assert_eq!(proj.x_to_time(mid_x), 60_000);
        assert_eq!(proj.x_to_time(-50.0), 10_000);
        assert_eq!(proj.x_to_time(500.0), 110_000);
    }

    #[test]
    fn hit_test_distinguishes_handles_pan_and_scrub() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 34.0));
        let proj = ui::timeline_bar::TimelineProjection::new(rect, 0, 100_000);

        assert_eq!(
            ui::timeline_bar::hit_test_track(proj, 50.0, 25_000, 75_000),
            ui::timeline_bar::DragKind::ResizeLeft
        );
        assert_eq!(
            ui::timeline_bar::hit_test_track(proj, 150.0, 25_000, 75_000),
            ui::timeline_bar::DragKind::ResizeRight
        );
        assert_eq!(
            ui::timeline_bar::hit_test_track(proj, 100.0, 25_000, 75_000),
            ui::timeline_bar::DragKind::PanWindow
        );
        assert_eq!(
            ui::timeline_bar::hit_test_track(proj, 10.0, 25_000, 75_000),
            ui::timeline_bar::DragKind::ScrubPlayhead
        );
    }

    #[test]
    fn drag_and_wheel_zoom_clamp_to_day_bounds_and_min_span() {
        let drag = ui::timeline_bar::ActiveDrag {
            kind: ui::timeline_bar::DragKind::ResizeLeft,
            anchor_utc_ms: 20_000,
            initial_start_utc_ms: 20_000,
            initial_end_utc_ms: 30_000,
        };
        assert_eq!(
            ui::timeline_bar::compute_drag_range(drag, 29_900, 0, 100_000),
            (29_000, 30_000)
        );

        let pan = ui::timeline_bar::ActiveDrag {
            kind: ui::timeline_bar::DragKind::PanWindow,
            anchor_utc_ms: 25_000,
            initial_start_utc_ms: 20_000,
            initial_end_utc_ms: 40_000,
        };
        assert_eq!(
            ui::timeline_bar::compute_drag_range(pan, 120_000, 0, 100_000),
            (80_000, 100_000)
        );

        let (lo, hi) = ui::timeline_bar::zoom_viewport_around(20_000, 60_000, 40_000, 0.5, 0, 100_000);
        assert_eq!((lo, hi), (30_000, 50_000));
    }

    #[test]
    fn formatting_helpers_render_fixed_width_utc_and_spans() {
        assert_eq!(ui::timeline_bar::format_utc_hms_ms(3_723_456), "01:02:03.456");
        assert_eq!(ui::timeline_bar::format_span_label(15_000), "15.0s");
        assert_eq!(ui::timeline_bar::format_span_label(300_000), "5m");
        assert_eq!(ui::timeline_bar::format_span_label(3_900_000), "1h 05m");
    }
}
