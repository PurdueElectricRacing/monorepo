pub mod color_scale;
pub mod gps_plot;
pub mod line_plot;
pub mod resample;
pub mod scatter_plot;
pub mod state_lane;

use crate::{action, model, pane, ui};

pub const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;
pub const MIN_ZOOM_SPAN_MS: i64 = 10;

const MIN_AXIS_SPAN: f64 = 1e-6;
const EPOCH_MS_ONE_DAY: i64 = 86_400_000;

const BULLSEYE_FILL_RADIUS: f32 = 5.4;
const BULLSEYE_INNER_RING_RADIUS: f32 = 6.0;
const BULLSEYE_INNER_RING_WIDTH: f32 = 1.6;
const BULLSEYE_OUTER_RING_RADIUS: f32 = 7.2;
const BULLSEYE_OUTER_RING_WIDTH: f32 = 1.2;

pub fn handle_2d_wheel_zoom(plot_ui: &mut egui_plot::PlotUi<'_>) {
    if ui::overlay::blocks_canvas_input(plot_ui.ctx()) || !plot_ui.response().hovered() {
        return;
    }
    let scroll_y = ui::raw_scroll_delta(plot_ui.ctx()).y;
    let zoom_delta = plot_ui.ctx().input(|input| input.zoom_delta());
    if let Some(scale) = ui::zoom_scale(scroll_y, zoom_delta) {
        let factor = (1.0 / scale) as f32;
        if factor.is_finite() && factor > 0.0 {
            let center = plot_ui
                .pointer_coordinate()
                .unwrap_or_else(|| plot_ui.plot_bounds().center());
            plot_ui.zoom_bounds(egui::Vec2::splat(factor), center);
        }
    }
}

pub fn nearest_point_index<T>(
    points: &[T],
    coord: egui_plot::PlotPoint,
    bounds: &egui_plot::PlotBounds,
    xy: impl Fn(&T) -> (f64, f64),
) -> Option<usize> {
    let x_span = bounds.width().max(MIN_AXIS_SPAN);
    let y_span = bounds.height().max(MIN_AXIS_SPAN);
    points
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let (ax, ay) = xy(a);
            let (bx, by) = xy(b);
            let da = ((ax - coord.x) / x_span).powi(2) + ((ay - coord.y) / y_span).powi(2);
            let db = ((bx - coord.x) / x_span).powi(2) + ((by - coord.y) / y_span).powi(2);
            da.total_cmp(&db)
        })
        .map(|(idx, _)| idx)
}

pub fn pause_if_playing(
    timeline: &model::TimelineViewport,
    pending_actions: &mut Vec<action::Action>,
) {
    if timeline.playing {
        pending_actions.push(action::Action::SetPlaying(false));
    }
}

pub fn seek_playhead(ctx: &mut pane::PaneContext<'_>, utc_ms: i64) {
    pause_if_playing(ctx.timeline, ctx.pending_actions);
    ctx.pending_actions
        .push(action::Action::SetPlayhead(utc_ms));
}

pub fn emit_pan(
    timeline: &model::TimelineViewport,
    delta_ms: i64,
    bounds: (i64, i64),
    record_undo: bool,
    pending_actions: &mut Vec<action::Action>,
) -> bool {
    if delta_ms == 0 {
        return false;
    }
    let (start_utc_ms, end_utc_ms) = model::TimelineViewport::panned_range(
        (timeline.start_utc_ms, timeline.end_utc_ms),
        delta_ms,
        bounds,
    );
    if start_utc_ms == timeline.start_utc_ms && end_utc_ms == timeline.end_utc_ms {
        return false;
    }
    pending_actions.push(if record_undo {
        action::Action::SetViewport {
            start_utc_ms,
            end_utc_ms,
        }
    } else {
        action::Action::PreviewViewport {
            start_utc_ms,
            end_utc_ms,
        }
    });
    true
}

pub fn emit_zoom(
    timeline: &model::TimelineViewport,
    anchor_ms: i64,
    scale: f64,
    bounds: (i64, i64),
    pending_actions: &mut Vec<action::Action>,
) {
    let (start_utc_ms, end_utc_ms) = model::TimelineViewport::zoomed_range(
        (timeline.start_utc_ms, timeline.end_utc_ms),
        anchor_ms,
        scale,
        MIN_ZOOM_SPAN_MS,
        bounds,
    );
    if start_utc_ms != timeline.start_utc_ms || end_utc_ms != timeline.end_utc_ms {
        pending_actions.push(action::Action::SetViewport {
            start_utc_ms,
            end_utc_ms,
        });
    }
}

pub fn show_options_menu(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::containers::menu::MenuButton::new("…")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, add_contents);
}

pub fn draw_playhead_bullseye(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    painter.circle_filled(center, BULLSEYE_FILL_RADIUS, color);
    painter.circle_stroke(
        center,
        BULLSEYE_INNER_RING_RADIUS,
        egui::Stroke::new(BULLSEYE_INNER_RING_WIDTH, egui::Color32::BLACK),
    );
    painter.circle_stroke(
        center,
        BULLSEYE_OUTER_RING_RADIUS,
        egui::Stroke::new(BULLSEYE_OUTER_RING_WIDTH, egui::Color32::WHITE),
    );
}

pub fn format_time_tick(origin_utc_ms: i64, rel_secs: f64, step_secs: f64) -> String {
    if origin_utc_ms >= EPOCH_MS_ONE_DAY {
        let utc_ms = origin_utc_ms.saturating_add((rel_secs * 1_000.0).round() as i64);
        if let Some(dt) = chrono::DateTime::from_timestamp_millis(utc_ms) {
            return if step_secs < 1.0 {
                dt.format("%H:%M:%S%.3f").to_string()
            } else {
                dt.format("%H:%M:%S").to_string()
            };
        }
    }

    let decimals = if step_secs >= 1.0 {
        0
    } else if step_secs >= 0.1 {
        1
    } else if step_secs >= 0.01 {
        2
    } else {
        3
    };
    format!("{rel_secs:.decimals$}s")
}
