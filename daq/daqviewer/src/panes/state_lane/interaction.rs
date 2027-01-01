use crate::{action, model, pane, panes, ui};

const MIN_FRAME_SPAN_MS: i64 = 2_000;
const FRAME_PADDING_NUMERATOR: i64 = 3;
const FRAME_PADDING_DENOMINATOR: i64 = 2;

struct PanDrag {
    lane_idx: usize,
    recorded_undo: bool,
    pending_dx: f32,
}

impl PanDrag {
    fn start(
        lane_idx: usize,
        timeline: &model::TimelineViewport,
        pending_actions: &mut Vec<action::Action>,
    ) -> Self {
        panes::pause_if_playing(timeline, pending_actions);
        Self {
            lane_idx,
            recorded_undo: false,
            pending_dx: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct TimeSpan {
    start_utc_ms: i64,
    duration_ms: u64,
}

impl TimeSpan {
    fn from_interval(iv: &daqcore::series::DiscreteInterval) -> Self {
        Self {
            start_utc_ms: iv.start_utc_ms,
            duration_ms: iv.end_utc_ms.saturating_sub(iv.start_utc_ms).max(0) as u64,
        }
    }
}

#[derive(Clone, Copy)]
struct ContextTarget {
    lane_idx: usize,
    span: TimeSpan,
}

#[derive(Default)]
pub struct InteractionState {
    pan: Option<PanDrag>,
    context_target: Option<ContextTarget>,
}

impl InteractionState {
    fn clear_pan(&mut self, lane_idx: usize) {
        if self.pan.as_ref().is_some_and(|p| p.lane_idx == lane_idx) {
            self.pan = None;
        }
    }
}

fn framed_interval_range(span: TimeSpan, day_bounds: (i64, i64)) -> (i64, i64) {
    let day_span = day_bounds.1.saturating_sub(day_bounds.0);
    if day_span <= 0 {
        return day_bounds;
    }
    let raw_span = i64::try_from(span.duration_ms).unwrap_or(i64::MAX);
    let padded_span = raw_span
        .saturating_mul(FRAME_PADDING_NUMERATOR)
        .checked_div(FRAME_PADDING_DENOMINATOR)
        .unwrap_or(raw_span);
    let target_span = padded_span.clamp(MIN_FRAME_SPAN_MS.min(day_span), day_span);
    let ideal_start = span
        .start_utc_ms
        .saturating_add(raw_span / 2)
        .saturating_sub(target_span / 2);
    model::TimelineViewport::clamped_range(ideal_start, target_span, day_bounds)
}

fn zoom_to_interval(
    span: TimeSpan,
    day_bounds: (i64, i64),
    timeline: &model::TimelineViewport,
    pending_actions: &mut Vec<action::Action>,
) {
    panes::pause_if_playing(timeline, pending_actions);
    let (start_utc_ms, end_utc_ms) = framed_interval_range(span, day_bounds);
    pending_actions.push(action::Action::SetViewport {
        start_utc_ms,
        end_utc_ms,
    });
}

pub fn jump_to_occurrence(
    occ: &daqcore::series::DiscreteInterval,
    day_bounds: (i64, i64),
    timeline: &model::TimelineViewport,
    pending_actions: &mut Vec<action::Action>,
) {
    zoom_to_interval(
        TimeSpan::from_interval(occ),
        day_bounds,
        timeline,
        pending_actions,
    );
    // Set playhead after SetViewport so off-viewport jumps are not clamped to the old window.
    pending_actions.push(action::Action::SetPlayhead(occ.start_utc_ms));
}

fn dx_to_delta_ms(dx: f32, strip_width: f32, window: panes::state_lane::StripWindow) -> i64 {
    (-(f64::from(dx)) / f64::from(strip_width.max(1.0)) * window.span_ms.get() as f64).round()
        as i64
}

pub fn handle_strip_input(
    ui: &mut egui::Ui,
    lane_idx: usize,
    lane: &panes::state_lane::QueriedLane<'_>,
    strip_resp: egui::Response,
    layout: &panes::state_lane::LaneLayout,
    state: &mut InteractionState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let strip_rect = strip_resp.rect;
    let sig_name = lane.spec.signal.as_str();

    if strip_resp.secondary_clicked() {
        state.context_target = strip_resp.interact_pointer_pos().and_then(|pos| {
            let ptr_ms = layout.window.x_to_time(strip_rect, pos.x);
            panes::state_lane::active_interval_at(lane.intervals(), ptr_ms).map(|iv| {
                ContextTarget {
                    lane_idx,
                    span: TimeSpan::from_interval(iv),
                }
            })
        });
    }

    let context_target = state
        .context_target
        .filter(|target| target.lane_idx == lane_idx);
    strip_resp.context_menu(|ui| {
        ui.label(egui::RichText::new(sig_name).strong());
        ui.separator();
        if let Some(target) = context_target {
            if ui.button("Zoom to interval").clicked() {
                zoom_to_interval(
                    target.span,
                    layout.day_bounds,
                    ctx.timeline,
                    ctx.pending_actions,
                );
                ui.close();
            }
        } else {
            ui.label(egui::RichText::new("No interval at cursor").weak().small());
        }
    });

    if ui::overlay::blocks_canvas_input(ui.ctx()) {
        state.clear_pan(lane_idx);
        return;
    }

    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        state.clear_pan(lane_idx);
    }

    if strip_resp.drag_started_by(egui::PointerButton::Primary) {
        state.pan = Some(PanDrag::start(lane_idx, ctx.timeline, ctx.pending_actions));
    }

    if let Some(pan) = state.pan.as_mut().filter(|p| p.lane_idx == lane_idx)
        && strip_resp.dragged_by(egui::PointerButton::Primary)
    {
        pan.pending_dx += strip_resp.drag_delta().x;
        let delta_ms = dx_to_delta_ms(pan.pending_dx, strip_rect.width(), layout.window);
        if delta_ms != 0 {
            pan.pending_dx = 0.0;
            if panes::emit_pan(
                ctx.timeline,
                delta_ms,
                layout.day_bounds,
                !pan.recorded_undo,
                ctx.pending_actions,
            ) {
                pan.recorded_undo = true;
            }
        }
    }

    if strip_resp.drag_stopped_by(egui::PointerButton::Primary) {
        state.clear_pan(lane_idx);
    }

    if strip_resp.double_clicked() {
        if let Some(pos) = strip_resp.interact_pointer_pos() {
            let ptr_ms = layout.window.x_to_time(strip_rect, pos.x);
            if let Some(iv) = panes::state_lane::active_interval_at(lane.intervals(), ptr_ms) {
                zoom_to_interval(
                    TimeSpan::from_interval(iv),
                    layout.day_bounds,
                    ctx.timeline,
                    ctx.pending_actions,
                );
            }
        }
    } else if strip_resp.clicked()
        && let Some(pos) = strip_resp.interact_pointer_pos()
    {
        panes::seek_playhead(ctx, layout.window.x_to_time(strip_rect, pos.x));
    }

    if strip_resp.hovered() {
        let scroll = ui::raw_scroll_delta(ui.ctx());
        let zoom_delta = ui.ctx().input(|i| i.zoom_delta());
        if let Some(scale) = ui::zoom_scale(scroll.y, zoom_delta) {
            let anchor_ms = strip_resp
                .hover_pos()
                .map(|pos| layout.window.x_to_time(strip_rect, pos.x))
                .unwrap_or_else(|| layout.window.midpoint_ms());
            panes::emit_zoom(
                ctx.timeline,
                anchor_ms,
                scale,
                layout.day_bounds,
                ctx.pending_actions,
            );
        } else if scroll.x != 0.0 {
            let delta_ms = dx_to_delta_ms(scroll.x, strip_rect.width(), layout.window);
            panes::emit_pan(
                ctx.timeline,
                delta_ms,
                layout.day_bounds,
                true,
                ctx.pending_actions,
            );
        }
    }

    if let Some(pos) = strip_resp.hover_pos() {
        let ptr_ms = layout.window.x_to_time(strip_rect, pos.x);
        let hovered_iv = panes::state_lane::active_interval_at(lane.intervals(), ptr_ms);
        strip_resp.on_hover_ui_at_pointer(|ui| {
            ui.label(egui::RichText::new(sig_name).strong());
            if let Some(iv) = hovered_iv {
                let label = panes::state_lane::resolve_label(iv);
                ui.label(format!("State: {label} (raw = {})", iv.raw_int));
                if let Some(priority) = lane.fault_priority {
                    ui.label(format!(
                        "Severity: {}",
                        panes::state_lane::fault_badge(priority)
                    ));
                }
                let span = TimeSpan::from_interval(iv);
                ui.label(format!(
                    "Duration: {}",
                    format_duration_ms(span.duration_ms)
                ));
            }
            ui.label(format!("UTC: {}", format_utc_ms(ptr_ms)));
        });
    }
}

fn format_duration_ms(dur_ms: u64) -> String {
    if dur_ms < 1_000 {
        format!("{dur_ms} ms")
    } else if dur_ms < 60_000 {
        format!("{:.2} s", dur_ms as f64 / 1_000.0)
    } else {
        let secs = dur_ms as f64 / 1_000.0;
        let mins = (secs / 60.0).floor() as u64;
        let rem = secs - (mins as f64) * 60.0;
        format!("{mins}m {rem:.1}s")
    }
}

fn format_utc_ms(utc_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(utc_ms)
        .map(|dt| dt.format("%H:%M:%S%.3f UTC").to_string())
        .unwrap_or_else(|| format!("{utc_ms} ms"))
}
