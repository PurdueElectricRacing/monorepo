pub mod color_scale;
pub mod gps_plot;
pub mod line_plot;
pub mod resample;
pub mod scatter_plot;

use crate::{action, pane, ui};

pub const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;

const MIN_AXIS_SPAN: f64 = 1e-6;
const MAX_AXIS_SPAN: f64 = 1e9;

const BULLSEYE_FILL_RADIUS: f32 = 5.4;
const BULLSEYE_INNER_RING_RADIUS: f32 = 6.0;
const BULLSEYE_INNER_RING_WIDTH: f32 = 1.6;
const BULLSEYE_OUTER_RING_RADIUS: f32 = 7.2;
const BULLSEYE_OUTER_RING_WIDTH: f32 = 1.2;

pub enum PlotNavAction {
    Reset,
    SetBounds(egui_plot::PlotBounds),
}

pub fn handle_2d_pan_zoom(plot_ui: &mut egui_plot::PlotUi<'_>) -> Option<PlotNavAction> {
    if ui::overlay::blocks_canvas_input(plot_ui.ctx()) {
        return None;
    }

    let response = plot_ui.response().clone();
    if response.double_clicked() {
        plot_ui.set_auto_bounds(egui::Vec2b::TRUE);
        return Some(PlotNavAction::Reset);
    }

    let mut bounds = plot_ui.plot_bounds();
    if !(bounds.is_valid() && bounds.width().is_finite() && bounds.height().is_finite()) {
        return None;
    }
    let [x_min, y_min] = bounds.min();
    let x_span = bounds.width().max(MIN_AXIS_SPAN);
    let y_span = bounds.height().max(MIN_AXIS_SPAN);

    let zoom_scale = if response.hovered() {
        let scroll_y = ui::raw_scroll_delta(plot_ui.ctx()).y;
        let zoom_delta = plot_ui.ctx().input(|input| input.zoom_delta());
        ui::zoom_scale(scroll_y, zoom_delta)
    } else {
        None
    };

    if let Some(scale) = zoom_scale {
        let anchor = plot_ui
            .pointer_coordinate()
            .unwrap_or_else(|| bounds.center());
        let new_x_span = (x_span * scale).clamp(MIN_AXIS_SPAN, MAX_AXIS_SPAN);
        let new_y_span = (y_span * scale).clamp(MIN_AXIS_SPAN, MAX_AXIS_SPAN);
        let rx = ((anchor.x - x_min) / x_span).clamp(0.0, 1.0);
        let ry = ((anchor.y - y_min) / y_span).clamp(0.0, 1.0);
        let nx_min = anchor.x - rx * new_x_span;
        let ny_min = anchor.y - ry * new_y_span;
        return Some(PlotNavAction::SetBounds(
            egui_plot::PlotBounds::from_min_max(
                [nx_min, ny_min],
                [nx_min + new_x_span, ny_min + new_y_span],
            ),
        ));
    }

    // egui_plot disables Sense::drag() when allow_drag(false), so track primary
    // drags directly via pointer press_origin and frame delta (skipping the initial
    // press frame whose delta is the pre-click move).
    let frame = *plot_ui.transform().frame();
    let drag_delta = plot_ui.ctx().input(|input| {
        let started_in_frame = input
            .pointer
            .press_origin()
            .is_some_and(|origin| frame.contains(origin));
        if started_in_frame && input.pointer.primary_down() && !input.pointer.primary_pressed() {
            input.pointer.delta()
        } else {
            egui::Vec2::ZERO
        }
    });
    if (drag_delta.x != 0.0 || drag_delta.y != 0.0) && frame.width() > 0.0 && frame.height() > 0.0 {
        let dx = -f64::from(drag_delta.x) / f64::from(frame.width()) * x_span;
        let dy = f64::from(drag_delta.y) / f64::from(frame.height()) * y_span;
        bounds.translate((dx, dy));
        return Some(PlotNavAction::SetBounds(bounds));
    }

    None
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

pub fn seek_playhead(ctx: &mut pane::PaneContext<'_>, utc_ms: i64) {
    if ctx.timeline.playing {
        ctx.pending_actions.push(action::Action::SetPlaying(false));
    }
    ctx.pending_actions
        .push(action::Action::SetPlayhead(utc_ms));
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
