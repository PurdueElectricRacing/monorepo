use crate::{action, model, ui};

const MIN_VIEWPORT_SPAN_MS: i64 = 1_000;
const TIMELINE_PANEL_HEIGHT: f32 = 68.0;
const TRANSPORT_ROW_HEIGHT: f32 = 24.0;
const TRACK_LANE_HEIGHT: f32 = 34.0;
const ROW_GAP: f32 = 4.0;
const MIN_BAR_WIDTH: f32 = 60.0;
const RATE_COMBO_WIDTH: f32 = 56.0;
const HANDLE_HIT_PX: f32 = 8.0;
const WHEEL_SCROLL_THRESHOLD: f32 = 0.5;
const WHEEL_ZOOM_IN_SCALE: f64 = 0.8;
const WHEEL_ZOOM_OUT_SCALE: f64 = 1.25;
const PARTITION_FILL_ALPHA: f32 = 0.45;
const VIEWPORT_BORDER_ALPHA: f32 = 0.75;
const GPS_PARTITION_COLOR: egui::Color32 = egui::Color32::from_rgb(22, 163, 74);
const PLAYBACK_RATES: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
const SPAN_PRESETS: [(&str, i64); 4] = [
    ("10s", 10_000),
    ("1m", 60_000),
    ("5m", 300_000),
    ("15m", 900_000),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimeRange {
    start: i64,
    end: i64,
}

impl TimeRange {
    fn span(self) -> i64 {
        (self.end - self.start).max(0)
    }

    fn is_non_empty(self) -> bool {
        self.end > self.start
    }

    fn midpoint(self) -> i64 {
        self.start + self.span() / 2
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragKind {
    ResizeLeft,
    ResizeRight,
    PanWindow,
    ScrubPlayhead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActiveDrag {
    kind: DragKind,
    anchor_utc_ms: i64,
    initial: TimeRange,
}

/// Ephemeral pointer drag state kept out of UndoSnapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimelineBar {
    active_drag: Option<ActiveDrag>,
    drag_preview: Option<TimeRange>,
}

impl TimelineBar {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        timeline: &model::TimelineViewport,
        theme: ui::theme::Theme,
        partitions: &[daqcore::catalog::PartitionSummary],
        pending_actions: &mut Vec<action::Action>,
    ) {
        let day_bounds = resolve_day_bounds(partitions, timeline);
        let visible = self.drag_preview.unwrap_or(TimeRange {
            start: timeline.start_utc_ms,
            end: timeline.end_utc_ms,
        });

        egui::TopBottomPanel::bottom("daqviewer_timeline_bar")
            .exact_height(TIMELINE_PANEL_HEIGHT)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                show_transport_row(ui, timeline, visible, day_bounds, pending_actions);
                self.show_track_lane(
                    ui,
                    timeline,
                    theme.palette(),
                    partitions,
                    day_bounds,
                    pending_actions,
                );
            });
    }

    fn show_track_lane(
        &mut self,
        ui: &mut egui::Ui,
        timeline: &model::TimelineViewport,
        palette: &ui::theme::Palette,
        partitions: &[daqcore::catalog::PartitionSummary],
        day_bounds: TimeRange,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let visible = self.drag_preview.unwrap_or(TimeRange {
            start: timeline.start_utc_ms,
            end: timeline.end_utc_ms,
        });
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(MIN_BAR_WIDTH), TRACK_LANE_HEIGHT),
            egui::Sense::click_and_drag(),
        );

        let projection = TimelineProjection::new(rect, day_bounds);
        let input_blocked = ui::overlay::blocks_canvas_input(ui.ctx());

        if day_bounds.is_non_empty() && !input_blocked {
            self.handle_track_interaction(ui, &response, projection, visible, pending_actions);
        } else if input_blocked {
            self.active_drag = None;
            self.drag_preview = None;
        }

        let painted = self.drag_preview.unwrap_or(visible);
        let painter = ui.painter_at(rect);

        painter.rect(
            rect,
            egui::CornerRadius::same(4),
            palette.plot_bg,
            egui::Stroke::new(1.0_f32, palette.grid_line),
            egui::StrokeKind::Inside,
        );

        if !day_bounds.is_non_empty() {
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
                    GPS_PARTITION_COLOR.gamma_multiply(PARTITION_FILL_ALPHA)
                }
                daqcore::ingest::clock::ClockConfidence::Manual => {
                    palette.fault_warn.gamma_multiply(PARTITION_FILL_ALPHA)
                }
            };
            painter.rect_filled(
                egui::Rect::from_x_y_ranges(x0..=x1, part_rect_y),
                egui::CornerRadius::same(2),
                fill,
            );
        }

        let vp_x0 = projection.time_to_x(painted.start);
        let vp_x1 = projection.time_to_x(painted.end).max(vp_x0 + 4.0);
        let vp_rect = egui::Rect::from_min_max(
            egui::pos2(vp_x0, rect.top() + 2.0),
            egui::pos2(vp_x1, rect.bottom() - 2.0),
        );
        painter.rect(
            vp_rect,
            egui::CornerRadius::same(3),
            palette.selection_fill,
            egui::Stroke::new(
                1.5_f32,
                palette.axis_text.gamma_multiply(VIEWPORT_BORDER_ALPHA),
            ),
            egui::StrokeKind::Inside,
        );

        let handle_stroke = egui::Stroke::new(2.0_f32, palette.axis_text);
        let handle_y = egui::Rangef::new(rect.top() + 7.0, rect.bottom() - 7.0);
        painter.line_segment(
            [
                egui::pos2(vp_x0 + 2.0, handle_y.min),
                egui::pos2(vp_x0 + 2.0, handle_y.max),
            ],
            handle_stroke,
        );
        painter.line_segment(
            [
                egui::pos2(vp_x1 - 2.0, handle_y.min),
                egui::pos2(vp_x1 - 2.0, handle_y.max),
            ],
            handle_stroke,
        );

        let playhead_x = projection.time_to_x(timeline.playhead_utc_ms);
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
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        projection: TimelineProjection,
        visible: TimeRange,
        pending_actions: &mut Vec<action::Action>,
    ) {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            let kind = hit_test_track(projection, pos.x, visible);
            let anchor_utc_ms = projection.x_to_time(pos.x);
            self.active_drag = Some(ActiveDrag {
                kind,
                anchor_utc_ms,
                initial: visible,
            });
            if kind == DragKind::ScrubPlayhead {
                pending_actions.push(action::Action::SetPlayhead(anchor_utc_ms));
            }
        }

        if response.dragged_by(egui::PointerButton::Primary)
            && let (Some(drag), Some(pos)) = (self.active_drag, response.interact_pointer_pos())
        {
            let pointer_utc = projection.x_to_time(pos.x);
            if drag.kind == DragKind::ScrubPlayhead {
                pending_actions.push(action::Action::SetPlayhead(pointer_utc));
            } else {
                self.drag_preview = Some(compute_drag_range(drag, pointer_utc, projection.bounds));
            }
        }

        if response.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some(range) = self.drag_preview.take() {
                pending_actions.push(action::Action::SetViewport {
                    start_utc_ms: range.start,
                    end_utc_ms: range.end,
                });
            }
            self.active_drag = None;
        } else if response.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            pending_actions.push(action::Action::SetPlayhead(projection.x_to_time(pos.x)));
        }

        if response.hovered() {
            let scroll_y = ui.ctx().input(|input| input.smooth_scroll_delta.y);
            if scroll_y.abs() > WHEEL_SCROLL_THRESHOLD {
                let anchor = response
                    .hover_pos()
                    .map(|pos| projection.x_to_time(pos.x))
                    .unwrap_or_else(|| visible.midpoint());
                let scale = if scroll_y > 0.0 {
                    WHEEL_ZOOM_IN_SCALE
                } else {
                    WHEEL_ZOOM_OUT_SCALE
                };
                let zoomed = zoom_viewport_around(visible, anchor, scale, projection.bounds);
                pending_actions.push(action::Action::SetViewport {
                    start_utc_ms: zoomed.start,
                    end_utc_ms: zoomed.end,
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TimelineProjection {
    rect: egui::Rect,
    bounds: TimeRange,
}

impl TimelineProjection {
    fn new(rect: egui::Rect, bounds: TimeRange) -> Self {
        let clamped = TimeRange {
            start: bounds.start,
            end: bounds.end.max(bounds.start + MIN_VIEWPORT_SPAN_MS),
        };
        Self {
            rect,
            bounds: clamped,
        }
    }

    fn time_to_x(self, utc_ms: i64) -> f32 {
        let width = self.rect.width().max(1.0);
        let ratio = (utc_ms - self.bounds.start) as f64 / self.bounds.span() as f64;
        self.rect.left() + (ratio.clamp(0.0, 1.0) as f32) * width
    }

    fn x_to_time(self, x: f32) -> i64 {
        let width = self.rect.width().max(1.0);
        let ratio = f64::from(((x - self.rect.left()) / width).clamp(0.0, 1.0));
        let offset = (ratio * self.bounds.span() as f64).round() as i64;
        (self.bounds.start + offset).clamp(self.bounds.start, self.bounds.end)
    }
}

fn show_transport_row(
    ui: &mut egui::Ui,
    timeline: &model::TimelineViewport,
    visible: TimeRange,
    day_bounds: TimeRange,
    pending_actions: &mut Vec<action::Action>,
) {
    let has_span = day_bounds.is_non_empty();
    ui.allocate_ui_with_layout(
        egui::vec2(
            ui.available_width().max(MIN_BAR_WIDTH),
            TRANSPORT_ROW_HEIGHT,
        ),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let play_label = if timeline.playing { "Pause" } else { "Play" };
            if ui
                .add_enabled(has_span, egui::Button::new(play_label).small())
                .on_hover_text("Toggle playback")
                .clicked()
            {
                pending_actions.push(action::Action::SetPlaying(!timeline.playing));
            }

            let rate_label = format_rate_label(timeline.playback_rate);
            egui::ComboBox::from_id_salt("daqviewer_playback_rate")
                .selected_text(rate_label)
                .width(RATE_COMBO_WIDTH)
                .show_ui(ui, |ui| {
                    for rate in PLAYBACK_RATES {
                        let selected = (timeline.playback_rate - rate).abs() < 0.01;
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
                format!("{} UTC", format_utc_hms_ms(timeline.playhead_utc_ms))
            } else {
                "--:--:--.--- UTC".to_owned()
            };
            ui.label(egui::RichText::new(playhead_text).monospace().strong());

            ui.separator();

            let span_label = format_span_label(visible.span());
            ui.label(egui::RichText::new(format!("Window: {span_label}")).weak());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(has_span, egui::Button::new("Fit").small())
                    .on_hover_text("Fit viewport to full track day")
                    .clicked()
                {
                    pending_actions.push(action::Action::SetViewport {
                        start_utc_ms: day_bounds.start,
                        end_utc_ms: day_bounds.end,
                    });
                }

                for (label, preset_ms) in SPAN_PRESETS.iter().rev() {
                    if ui
                        .add_enabled(has_span, egui::Button::new(*label).small())
                        .on_hover_text("Set viewport span around playhead")
                        .clicked()
                    {
                        let span = (*preset_ms).min(day_bounds.span().max(MIN_VIEWPORT_SPAN_MS));
                        let max_start = (day_bounds.end - span).max(day_bounds.start);
                        let start = (timeline.playhead_utc_ms - span / 2)
                            .clamp(day_bounds.start, max_start);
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

fn hit_test_track(projection: TimelineProjection, pointer_x: f32, visible: TimeRange) -> DragKind {
    let left_x = projection.time_to_x(visible.start);
    let right_x = projection.time_to_x(visible.end);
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

fn compute_drag_range(drag: ActiveDrag, pointer_utc_ms: i64, bounds: TimeRange) -> TimeRange {
    let max_end = bounds.end.max(bounds.start + MIN_VIEWPORT_SPAN_MS);
    match drag.kind {
        DragKind::ResizeLeft => {
            let max_start = (drag.initial.end - MIN_VIEWPORT_SPAN_MS).max(bounds.start);
            let start = pointer_utc_ms.clamp(bounds.start, max_start);
            TimeRange {
                start,
                end: drag.initial.end.clamp(start, max_end),
            }
        }
        DragKind::ResizeRight => {
            let min_end = (drag.initial.start + MIN_VIEWPORT_SPAN_MS).min(max_end);
            let end = pointer_utc_ms.clamp(min_end, max_end);
            TimeRange {
                start: drag.initial.start.clamp(bounds.start, end),
                end,
            }
        }
        DragKind::PanWindow => {
            let span = drag
                .initial
                .span()
                .clamp(MIN_VIEWPORT_SPAN_MS, max_end - bounds.start);
            let delta = pointer_utc_ms - drag.anchor_utc_ms;
            let max_start = (max_end - span).max(bounds.start);
            let start = (drag.initial.start + delta).clamp(bounds.start, max_start);
            TimeRange {
                start,
                end: start + span,
            }
        }
        DragKind::ScrubPlayhead => drag.initial,
    }
}

fn zoom_viewport_around(
    visible: TimeRange,
    anchor_utc_ms: i64,
    scale: f64,
    bounds: TimeRange,
) -> TimeRange {
    let max_end = bounds.end.max(bounds.start + MIN_VIEWPORT_SPAN_MS);
    let day_span = max_end - bounds.start;
    let current_span = visible.span().clamp(MIN_VIEWPORT_SPAN_MS, day_span);
    let target_span = ((current_span as f64) * scale)
        .round()
        .clamp(MIN_VIEWPORT_SPAN_MS as f64, day_span as f64) as i64;

    let anchor_ratio =
        ((anchor_utc_ms - visible.start) as f64 / current_span as f64).clamp(0.0, 1.0);
    let ideal_start = anchor_utc_ms - ((target_span as f64) * anchor_ratio).round() as i64;
    let max_start = (max_end - target_span).max(bounds.start);
    let start = ideal_start.clamp(bounds.start, max_start);
    TimeRange {
        start,
        end: start + target_span,
    }
}

fn resolve_day_bounds(
    partitions: &[daqcore::catalog::PartitionSummary],
    timeline: &model::TimelineViewport,
) -> TimeRange {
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
        TimeRange { start: lo, end: hi }
    } else {
        TimeRange {
            start: timeline.start_utc_ms,
            end: timeline.end_utc_ms,
        }
    }
}

fn format_utc_hms_ms(utc_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(utc_ms)
        .map(|dt| dt.format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "--:--:--.---".to_owned())
}

fn format_span_label(span_ms: i64) -> String {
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

fn format_rate_label(rate: f32) -> String {
    if (rate - rate.round()).abs() < 0.01 {
        format!("{}x", rate.round() as i32)
    } else {
        format!("{rate}x")
    }
}
