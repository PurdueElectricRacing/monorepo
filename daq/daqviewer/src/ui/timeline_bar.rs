use crate::{action, model, ui};
use std::collections::HashSet;

pub const MIN_VIEWPORT_SPAN_MS: i64 = 1_000;
const TIMELINE_PANEL_HEIGHT: f32 = 68.0;
const TRANSPORT_ROW_HEIGHT: f32 = 24.0;
const TRACK_LANE_HEIGHT: f32 = 34.0;
const HANDLE_HIT_PX: f32 = 8.0;
const PLAYBACK_RATES: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
const SPAN_PRESETS: [(&str, i64); 4] = [
    ("10s", 10_000),
    ("1m", 60_000),
    ("5m", 300_000),
    ("15m", 900_000),
];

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
            (
                drag.initial_start_utc_ms.clamp(day_min_ms, new_end),
                new_end,
            )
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

    let anchor_ratio =
        ((anchor_utc_ms - start_utc_ms) as f64 / current_span as f64).clamp(0.0, 1.0);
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

pub fn show(
    ctx: &egui::Context,
    viewer: &model::ViewerModel,
    state: &mut TimelineBarState,
    pending_actions: &mut Vec<action::Action>,
) {
    let partitions = active_partition_summaries(viewer);
    let (day_min_ms, day_max_ms) = resolve_day_bounds(&partitions, &viewer.timeline);
    let (visible_start, visible_end) = state
        .drag_preview
        .unwrap_or((viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms));

    egui::TopBottomPanel::bottom("daqviewer_timeline_bar")
        .exact_height(TIMELINE_PANEL_HEIGHT)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            show_transport_row(
                ui,
                viewer,
                visible_start,
                visible_end,
                day_min_ms,
                day_max_ms,
                pending_actions,
            );
            show_track_lane(
                ui,
                viewer,
                &partitions,
                visible_start,
                visible_end,
                day_min_ms,
                day_max_ms,
                state,
                pending_actions,
            );
        });
}

fn show_transport_row(
    ui: &mut egui::Ui,
    viewer: &model::ViewerModel,
    visible_start: i64,
    visible_end: i64,
    day_min_ms: i64,
    day_max_ms: i64,
    pending_actions: &mut Vec<action::Action>,
) {
    let has_span = day_max_ms > day_min_ms;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width().max(60.0), TRANSPORT_ROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let play_label = if viewer.timeline.playing {
                "Pause"
            } else {
                "Play"
            };
            if ui
                .add_enabled(has_span, egui::Button::new(play_label).small())
                .on_hover_text("Toggle playback")
                .clicked()
            {
                pending_actions.push(action::Action::SetPlaying(!viewer.timeline.playing));
            }

            let rate_label = format_rate_label(viewer.timeline.playback_rate);
            egui::ComboBox::from_id_salt("daqviewer_playback_rate")
                .selected_text(rate_label)
                .width(56.0)
                .show_ui(ui, |ui| {
                    for rate in PLAYBACK_RATES {
                        let selected = (viewer.timeline.playback_rate - rate).abs() < 0.01;
                        if ui
                            .selectable_label(selected, format_rate_label(rate))
                            .clicked()
                        {
                            pending_actions.push(action::Action::SetPlaybackRate(rate));
                        }
                    }
                });

            ui.separator();

            let playhead_text = if has_span {
                format!("{} UTC", format_utc_hms_ms(viewer.timeline.playhead_utc_ms))
            } else {
                "--:--:--.--- UTC".to_owned()
            };
            ui.label(egui::RichText::new(playhead_text).monospace().strong());

            ui.separator();

            let span_label = format_span_label(visible_end - visible_start);
            ui.label(egui::RichText::new(format!("Window: {span_label}")).weak());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(has_span, egui::Button::new("Fit").small())
                    .on_hover_text("Fit viewport to full track day")
                    .clicked()
                {
                    pending_actions.push(action::Action::SetViewport {
                        start_utc_ms: day_min_ms,
                        end_utc_ms: day_max_ms,
                    });
                }

                for (label, preset_ms) in SPAN_PRESETS.iter().rev() {
                    if ui
                        .add_enabled(has_span, egui::Button::new(*label).small())
                        .on_hover_text("Set viewport span around playhead")
                        .clicked()
                    {
                        let half = preset_ms / 2;
                        let span =
                            (*preset_ms).min((day_max_ms - day_min_ms).max(MIN_VIEWPORT_SPAN_MS));
                        let max_start = (day_max_ms - span).max(day_min_ms);
                        let start =
                            (viewer.timeline.playhead_utc_ms - half).clamp(day_min_ms, max_start);
                        pending_actions.push(action::Action::SetViewport {
                            start_utc_ms: start,
                            end_utc_ms: start + span,
                        });
                    }
                }
            });
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn show_track_lane(
    ui: &mut egui::Ui,
    viewer: &model::ViewerModel,
    partitions: &[daqcore::catalog::PartitionSummary],
    visible_start: i64,
    visible_end: i64,
    day_min_ms: i64,
    day_max_ms: i64,
    state: &mut TimelineBarState,
    pending_actions: &mut Vec<action::Action>,
) {
    let palette = viewer.theme.palette();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(60.0), TRACK_LANE_HEIGHT),
        egui::Sense::click_and_drag(),
    );

    let projection = TimelineProjection::new(rect, day_min_ms, day_max_ms);
    let has_span = day_max_ms > day_min_ms;
    let input_blocked = ui::overlay::blocks_canvas_input(ui.ctx());

    if has_span && !input_blocked {
        handle_track_interaction(
            ui,
            &response,
            projection,
            visible_start,
            visible_end,
            state,
            pending_actions,
        );
    } else if input_blocked {
        state.active_drag = None;
        state.drag_preview = None;
    }

    let (paint_start, paint_end) = state.drag_preview.unwrap_or((visible_start, visible_end));
    let painter = ui.painter_at(rect);

    painter.rect(
        rect,
        egui::CornerRadius::same(4),
        palette.plot_bg,
        egui::Stroke::new(1.0_f32, palette.grid_line),
        egui::StrokeKind::Inside,
    );

    if !has_span {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No partitions loaded",
            egui::FontId::proportional(11.0),
            palette.muted_text,
        );
        return;
    }

    let part_rect_y = egui::Rangef::new(rect.top() + 6.0, rect.bottom() - 6.0);
    for part in partitions {
        let x0 = projection.time_to_x(part.descriptor.start_utc_ms);
        let x1 = projection
            .time_to_x(part.descriptor.end_utc_ms)
            .max(x0 + 2.0);
        let fill = match part.clock_confidence {
            daqcore::ingest::clock::ClockConfidence::GpsSynced => {
                egui::Color32::from_rgb(22, 163, 74).gamma_multiply(0.45)
            }
            daqcore::ingest::clock::ClockConfidence::Manual => {
                palette.fault_warn.gamma_multiply(0.45)
            }
        };
        painter.rect_filled(
            egui::Rect::from_x_y_ranges(x0..=x1, part_rect_y),
            egui::CornerRadius::same(2),
            fill,
        );
    }

    let vp_x0 = projection.time_to_x(paint_start);
    let vp_x1 = projection.time_to_x(paint_end).max(vp_x0 + 4.0);
    let vp_rect = egui::Rect::from_min_max(
        egui::pos2(vp_x0, rect.top() + 2.0),
        egui::pos2(vp_x1, rect.bottom() - 2.0),
    );
    painter.rect(
        vp_rect,
        egui::CornerRadius::same(3),
        palette.selection_fill,
        egui::Stroke::new(1.5_f32, palette.axis_text.gamma_multiply(0.75)),
        egui::StrokeKind::Inside,
    );

    let handle_color = palette.axis_text;
    let handle_y = egui::Rangef::new(rect.top() + 7.0, rect.bottom() - 7.0);
    painter.line_segment(
        [
            egui::pos2(vp_x0 + 2.0, handle_y.min),
            egui::pos2(vp_x0 + 2.0, handle_y.max),
        ],
        egui::Stroke::new(2.0_f32, handle_color),
    );
    painter.line_segment(
        [
            egui::pos2(vp_x1 - 2.0, handle_y.min),
            egui::pos2(vp_x1 - 2.0, handle_y.max),
        ],
        egui::Stroke::new(2.0_f32, handle_color),
    );

    let playhead_x = projection.time_to_x(viewer.timeline.playhead_utc_ms);
    painter.line_segment(
        [
            egui::pos2(playhead_x, rect.top() + 1.0),
            egui::pos2(playhead_x, rect.bottom() - 1.0),
        ],
        egui::Stroke::new(2.0_f32, palette.playhead),
    );
    let head = [
        egui::pos2(playhead_x - 4.0, rect.top() + 1.0),
        egui::pos2(playhead_x + 4.0, rect.top() + 1.0),
        egui::pos2(playhead_x, rect.top() + 7.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        head.to_vec(),
        palette.playhead,
        egui::Stroke::NONE,
    ));
}

fn handle_track_interaction(
    ui: &egui::Ui,
    response: &egui::Response,
    projection: TimelineProjection,
    visible_start: i64,
    visible_end: i64,
    state: &mut TimelineBarState,
    pending_actions: &mut Vec<action::Action>,
) {
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let kind = hit_test_track(projection, pos.x, visible_start, visible_end);
        let anchor_utc_ms = projection.x_to_time(pos.x);
        state.active_drag = Some(ActiveDrag {
            kind,
            anchor_utc_ms,
            initial_start_utc_ms: visible_start,
            initial_end_utc_ms: visible_end,
        });
        if kind == DragKind::ScrubPlayhead {
            pending_actions.push(action::Action::SetPlayhead(anchor_utc_ms));
        }
    }

    if response.dragged_by(egui::PointerButton::Primary)
        && let (Some(drag), Some(pos)) = (state.active_drag, response.interact_pointer_pos())
    {
        let pointer_utc = projection.x_to_time(pos.x);
        if drag.kind == DragKind::ScrubPlayhead {
            pending_actions.push(action::Action::SetPlayhead(pointer_utc));
        } else {
            let range = compute_drag_range(
                drag,
                pointer_utc,
                projection.day_min_ms,
                projection.day_max_ms,
            );
            state.drag_preview = Some(range);
        }
    }

    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some((start_utc_ms, end_utc_ms)) = state.drag_preview.take() {
            pending_actions.push(action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            });
        }
        state.active_drag = None;
    } else if response.clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        pending_actions.push(action::Action::SetPlayhead(projection.x_to_time(pos.x)));
    }

    if response.hovered() {
        let scroll_y = ui.ctx().input(|input| input.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            let anchor = response
                .hover_pos()
                .map(|pos| projection.x_to_time(pos.x))
                .unwrap_or((visible_start + visible_end) / 2);
            let scale = if scroll_y > 0.0 { 0.8 } else { 1.25 };
            let (start_utc_ms, end_utc_ms) = zoom_viewport_around(
                visible_start,
                visible_end,
                anchor,
                scale,
                projection.day_min_ms,
                projection.day_max_ms,
            );
            pending_actions.push(action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            });
        }
    }
}

fn active_partition_summaries(
    viewer: &model::ViewerModel,
) -> Vec<daqcore::catalog::PartitionSummary> {
    let Some(day_id) = viewer.active_day.as_deref() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut summaries = Vec::new();

    for part in &viewer.local_catalog.partitions {
        if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
            summaries.push(part.clone());
        }
    }
    if let Some(remote) = &viewer.remote_catalog {
        for part in &remote.partitions {
            if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
                summaries.push(part.clone());
            }
        }
    }
    summaries.sort_by_key(|part| part.descriptor.start_utc_ms);
    summaries
}

fn resolve_day_bounds(
    partitions: &[daqcore::catalog::PartitionSummary],
    timeline: &model::TimelineViewport,
) -> (i64, i64) {
    if let Some(first) = partitions.first() {
        let mut lo = first.descriptor.start_utc_ms;
        let mut hi = first.descriptor.end_utc_ms;
        for part in &partitions[1..] {
            lo = lo.min(part.descriptor.start_utc_ms);
            hi = hi.max(part.descriptor.end_utc_ms);
        }
        if timeline.end_utc_ms > timeline.start_utc_ms {
            lo = lo.min(timeline.start_utc_ms);
            hi = hi.max(timeline.end_utc_ms);
        }
        (lo, hi)
    } else {
        (timeline.start_utc_ms, timeline.end_utc_ms)
    }
}

fn format_rate_label(rate: f32) -> String {
    if (rate - rate.round()).abs() < 0.01 {
        format!("{}x", rate.round() as i32)
    } else {
        format!("{rate}x")
    }
}

#[cfg(test)]
mod tests {
    use crate::{action, effect, model, ui};
    use std::num;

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

        let (lo, hi) =
            ui::timeline_bar::zoom_viewport_around(20_000, 60_000, 40_000, 0.5, 0, 100_000);
        assert_eq!((lo, hi), (30_000, 50_000));
    }

    #[test]
    fn formatting_helpers_render_fixed_width_utc_and_spans() {
        assert_eq!(
            ui::timeline_bar::format_utc_hms_ms(3_723_456),
            "01:02:03.456"
        );
        assert_eq!(ui::timeline_bar::format_span_label(15_000), "15.0s");
        assert_eq!(ui::timeline_bar::format_span_label(300_000), "5m");
        assert_eq!(ui::timeline_bar::format_span_label(3_900_000), "1h 05m");
    }

    fn viewer_with_partition() -> model::ViewerModel {
        let mut viewer = model::ViewerModel::new(
            num::NonZeroUsize::new(16).unwrap(),
            num::NonZeroUsize::new(16).unwrap(),
        );
        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Local,
            snapshot: daqcore::catalog::CatalogSnapshot {
                partitions: vec![daqcore::catalog::PartitionSummary {
                    day_id: "2027-04-12".to_owned(),
                    descriptor: daqcore::query::PartitionDescriptor {
                        partition_id: "p1".to_owned(),
                        asset_id: "per27".to_owned(),
                        superdbc_hash: "abc".to_owned(),
                        start_utc_ms: 0,
                        end_utc_ms: 100_000,
                    },
                    clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
                }],
                ..Default::default()
            },
        });
        let mut effects = Vec::new();
        viewer.apply(
            action::Action::SelectDay("2027-04-12".to_owned()),
            &mut effects,
        );
        viewer
    }

    #[test]
    fn timeline_bar_maintains_constant_height_across_states() {
        let ctx = egui::Context::default();
        let mut state = ui::timeline_bar::TimelineBarState::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 600.0),
            )),
            ..Default::default()
        };

        let mut measure_central_bottom = |viewer: &model::ViewerModel| -> f32 {
            let mut bottom = 0.0_f32;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                let mut actions = Vec::new();
                ui::timeline_bar::show(ctx, viewer, &mut state, &mut actions);
                egui::CentralPanel::default().show(ctx, |ui| {
                    bottom = ui.max_rect().bottom();
                });
            });
            bottom
        };

        let empty_viewer = model::ViewerModel::new(
            num::NonZeroUsize::new(16).unwrap(),
            num::NonZeroUsize::new(16).unwrap(),
        );
        let empty_bottom = measure_central_bottom(&empty_viewer);

        let mut active_viewer = viewer_with_partition();
        let active_bottom = measure_central_bottom(&active_viewer);

        let mut effects = Vec::new();
        active_viewer.apply(action::Action::SetPlaying(true), &mut effects);
        let playing_bottom = measure_central_bottom(&active_viewer);

        assert!((empty_bottom - active_bottom).abs() < 0.01);
        assert!((active_bottom - playing_bottom).abs() < 0.01);
    }

    #[test]
    fn overlay_blocks_timeline_pointer_interaction() {
        let ctx = egui::Context::default();
        let viewer = viewer_with_partition();
        let mut state = ui::timeline_bar::TimelineBarState {
            active_drag: Some(ui::timeline_bar::ActiveDrag {
                kind: ui::timeline_bar::DragKind::PanWindow,
                anchor_utc_ms: 50_000,
                initial_start_utc_ms: 0,
                initial_end_utc_ms: 100_000,
            }),
            drag_preview: Some((10_000, 90_000)),
        };

        let mut raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 600.0),
            )),
            ..Default::default()
        };
        raw_input
            .events
            .push(egui::Event::PointerMoved(egui::pos2(500.0, 580.0)));
        raw_input.events.push(egui::Event::PointerButton {
            pos: egui::pos2(500.0, 580.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });

        let mut actions = Vec::new();
        let _ = ctx.run(raw_input, |ctx| {
            ui::overlay::set_active(ctx, true);
            ui::timeline_bar::show(ctx, &viewer, &mut state, &mut actions);
        });

        assert!(actions.is_empty());
        assert!(state.active_drag.is_none());
        assert!(state.drag_preview.is_none());
    }
}
