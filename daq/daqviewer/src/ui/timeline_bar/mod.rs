use crate::{action, model, ui};

const MIN_VIEWPORT_SPAN_MS: i64 = 1_000;
const MIN_STEP_MS: i64 = 100;
const STEP_VIEWPORT_DIVISOR: i64 = 20;
const TIMELINE_PANEL_HEIGHT: f32 = 76.0;
const TRACK_LANE_HEIGHT: f32 = 32.0;
const VIEWPORT_STRIP_HEIGHT: f32 = 4.0;
const TRANSPORT_ROW_HEIGHT: f32 = 24.0;
const ROW_GAP: f32 = 4.0;
const MIN_BAR_WIDTH: f32 = 60.0;
const CENTER_DECK_WIDTH: f32 = 270.0;
const SPAN_COMBO_WIDTH: f32 = 52.0;
const RATE_COMBO_WIDTH: f32 = 42.0;
const SKIP_BUTTON_SIZE: egui::Vec2 = egui::vec2(20.0, TRANSPORT_ROW_HEIGHT);
const STEP_BUTTON_SIZE: egui::Vec2 = egui::vec2(18.0, TRANSPORT_ROW_HEIGHT);
const PLAY_BUTTON_SIZE: egui::Vec2 = egui::vec2(24.0, TRANSPORT_ROW_HEIGHT - 2.0);
const PLAY_FILL_ALPHA: f32 = 0.18;
const PLAY_STROKE_ALPHA: f32 = 0.75;
const EMPTY_TIMESTAMP: &str = "----/--/--  --:--:--.---";
const HANDLE_HIT_PX: f32 = 8.0;
const WHEEL_ZOOM_SENSITIVITY: f64 = 0.004;
const PARTITION_FILL_ALPHA: f32 = 0.30;
const VIEWPORT_STRIP_ALPHA: f32 = 0.75;
const PLAYBACK_RATES: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
const SPAN_PRESETS: [(&str, i64); 6] = [
    ("10s", 10_000),
    ("1m", 60_000),
    ("5m", 300_000),
    ("15m", 900_000),
    ("30m", 1_800_000),
    ("1h", 3_600_000),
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

    fn contains(self, utc_ms: i64) -> bool {
        utc_ms >= self.start && utc_ms <= self.end
    }

    fn clamped_window(ideal_start: i64, span: i64, bounds: Self) -> Self {
        let max_start = (bounds.end - span).max(bounds.start);
        let start = ideal_start.clamp(bounds.start, max_start);
        Self {
            start,
            end: start + span,
        }
    }

    fn centered_on(center_utc_ms: i64, span: i64, bounds: Self) -> Self {
        let clamped_span = span.clamp(
            MIN_VIEWPORT_SPAN_MS,
            bounds.span().max(MIN_VIEWPORT_SPAN_MS),
        );
        Self::clamped_window(center_utc_ms - clamped_span / 2, clamped_span, bounds)
    }

    fn into_action(self) -> action::Action {
        action::Action::SetViewport {
            start_utc_ms: self.start,
            end_utc_ms: self.end,
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DragPreview {
    range: TimeRange,
    playhead_utc_ms: Option<i64>,
}

/// Ephemeral pointer drag state kept out of UndoSnapshot.
#[derive(Debug, Default)]
pub struct TimelineBar {
    active_drag: Option<ActiveDrag>,
    drag_preview: Option<DragPreview>,
}

impl TimelineBar {
    fn visible_range(&self, timeline: &model::TimelineViewport) -> TimeRange {
        self.drag_preview
            .map(|preview| preview.range)
            .unwrap_or(TimeRange {
                start: timeline.start_utc_ms,
                end: timeline.end_utc_ms,
            })
    }

    fn visible_playhead(&self, timeline: &model::TimelineViewport) -> i64 {
        self.drag_preview
            .and_then(|preview| preview.playhead_utc_ms)
            .unwrap_or(timeline.playhead_utc_ms)
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        timeline: &model::TimelineViewport,
        theme: ui::theme::Theme,
        partitions: &[daqcore::catalog::PartitionSummary],
        pending_actions: &mut Vec<action::Action>,
    ) {
        let palette = theme.palette();
        let day_bounds = resolve_day_bounds(partitions, timeline);

        egui::TopBottomPanel::bottom("daqviewer_timeline_bar")
            .exact_height(TIMELINE_PANEL_HEIGHT)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                self.show_track_lane(
                    ui,
                    timeline,
                    palette,
                    partitions,
                    day_bounds,
                    pending_actions,
                );
                self.show_transport_row(ui, timeline, palette, day_bounds, pending_actions);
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
        let visible = self.visible_range(timeline);
        let total_height = TRACK_LANE_HEIGHT + ROW_GAP + VIEWPORT_STRIP_HEIGHT;
        let (outer_rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(MIN_BAR_WIDTH), total_height),
            egui::Sense::click_and_drag(),
        );

        let lane_rect = egui::Rect::from_min_size(
            outer_rect.min,
            egui::vec2(outer_rect.width(), TRACK_LANE_HEIGHT),
        );
        let strip_rect = egui::Rect::from_min_size(
            egui::pos2(outer_rect.left(), lane_rect.bottom() + ROW_GAP),
            egui::vec2(outer_rect.width(), VIEWPORT_STRIP_HEIGHT),
        );

        let projection = TimelineProjection::new(lane_rect, day_bounds);
        let input_blocked = ui::overlay::blocks_canvas_input(ui.ctx());

        if day_bounds.is_non_empty() && !input_blocked {
            self.handle_track_interaction(ui, &response, projection, visible, pending_actions);
        } else if input_blocked {
            self.active_drag = None;
            self.drag_preview = None;
        }

        let painted = self.visible_range(timeline);
        let painter = ui.painter_at(outer_rect);

        painter.rect(
            lane_rect,
            egui::CornerRadius::same(3),
            palette.plot_bg,
            egui::Stroke::new(1.0_f32, palette.grid_line),
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(strip_rect, egui::CornerRadius::same(2), palette.grid_line);

        if !day_bounds.is_non_empty() {
            painter.text(
                lane_rect.center(),
                egui::Align2::CENTER_CENTER,
                "No partitions loaded",
                egui::FontId::proportional(11.0),
                palette.muted_text,
            );
            return;
        }

        let part_y = egui::Rangef::new(lane_rect.top() + 3.0, lane_rect.bottom() - 3.0);
        for part in partitions {
            let x0 = projection.time_to_x(part.descriptor.start_utc_ms);
            let x1 = projection
                .time_to_x(part.descriptor.end_utc_ms)
                .max(x0 + 2.0);
            let base_color = match part.clock_confidence {
                daqcore::ingest::clock::ClockConfidence::GpsSynced => palette.fault_info,
                daqcore::ingest::clock::ClockConfidence::Manual => palette.fault_warn,
            };
            painter.rect_filled(
                egui::Rect::from_x_y_ranges(x0..=x1, part_y),
                egui::CornerRadius::same(2),
                base_color.gamma_multiply(PARTITION_FILL_ALPHA),
            );
        }

        let vp_x0 = projection.time_to_x(painted.start);
        let vp_x1 = projection.time_to_x(painted.end).max(vp_x0 + 4.0);
        let vp_rect = egui::Rect::from_min_max(
            egui::pos2(vp_x0, lane_rect.top() + 1.0),
            egui::pos2(vp_x1, lane_rect.bottom() - 1.0),
        );
        painter.rect(
            vp_rect,
            egui::CornerRadius::same(3),
            palette.selection_bg,
            egui::Stroke::new(1.5_f32, palette.accent),
            egui::StrokeKind::Inside,
        );

        let handle_stroke = egui::Stroke::new(2.0_f32, palette.accent);
        let handle_y = egui::Rangef::new(lane_rect.top() + 6.0, lane_rect.bottom() - 6.0);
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

        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(vp_x0, strip_rect.top()),
                egui::pos2(vp_x1, strip_rect.bottom()),
            ),
            egui::CornerRadius::same(2),
            palette.accent.gamma_multiply(VIEWPORT_STRIP_ALPHA),
        );

        let playhead_x = projection.time_to_x(self.visible_playhead(timeline));
        painter.line_segment(
            [
                egui::pos2(playhead_x, lane_rect.top() + 1.0),
                egui::pos2(playhead_x, lane_rect.bottom() - 1.0),
            ],
            egui::Stroke::new(2.0_f32, palette.playhead),
        );
        let head = [
            egui::pos2(playhead_x - 4.0, lane_rect.top() + 1.0),
            egui::pos2(playhead_x + 4.0, lane_rect.top() + 1.0),
            egui::pos2(playhead_x, lane_rect.top() + 7.0),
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
            let drag = ActiveDrag {
                kind,
                anchor_utc_ms,
                initial: visible,
            };
            self.active_drag = Some(drag);
            if kind == DragKind::ScrubPlayhead {
                self.drag_preview = Some(DragPreview {
                    range: compute_drag_range(drag, anchor_utc_ms, projection.bounds),
                    playhead_utc_ms: Some(anchor_utc_ms),
                });
            }
        }

        if response.dragged_by(egui::PointerButton::Primary)
            && let (Some(drag), Some(pos)) = (self.active_drag, response.interact_pointer_pos())
        {
            let pointer_utc = projection.x_to_time(pos.x);
            self.drag_preview = Some(DragPreview {
                range: compute_drag_range(drag, pointer_utc, projection.bounds),
                playhead_utc_ms: (drag.kind == DragKind::ScrubPlayhead).then_some(pointer_utc),
            });
        }

        if response.drag_stopped_by(egui::PointerButton::Primary) {
            let initial = self.active_drag.take().map(|drag| drag.initial);
            if let Some(preview) = self.drag_preview.take() {
                if initial != Some(preview.range) {
                    pending_actions.push(preview.range.into_action());
                }
                if let Some(playhead_utc_ms) = preview.playhead_utc_ms {
                    pending_actions.push(action::Action::SetPlayhead(playhead_utc_ms));
                }
            }
        } else if response.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            let target_utc = projection.x_to_time(pos.x);
            if !visible.contains(target_utc) {
                let recentered =
                    TimeRange::centered_on(target_utc, visible.span(), projection.bounds);
                if recentered != visible {
                    pending_actions.push(recentered.into_action());
                }
            }
            pending_actions.push(action::Action::SetPlayhead(target_utc));
        }

        if response.hovered() {
            let scroll_y = ui.ctx().input(|input| input.raw_scroll_delta.y);
            if scroll_y != 0.0 {
                let anchor = response
                    .hover_pos()
                    .map(|pos| projection.x_to_time(pos.x))
                    .unwrap_or_else(|| visible.midpoint());
                let scale = (-f64::from(scroll_y) * WHEEL_ZOOM_SENSITIVITY).exp();
                let zoomed = zoom_viewport_around(visible, anchor, scale, projection.bounds);
                if zoomed != visible {
                    pending_actions.push(zoomed.into_action());
                }
            }
        }
    }
    fn show_transport_row(
        &self,
        ui: &mut egui::Ui,
        timeline: &model::TimelineViewport,
        palette: &ui::theme::Palette,
        day_bounds: TimeRange,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let visible = self.visible_range(timeline);
        let playhead_utc_ms = self.visible_playhead(timeline);
        let has_span = day_bounds.is_non_empty();
        let (row_rect, _) = ui.allocate_exact_size(
            egui::vec2(
                ui.available_width().max(MIN_BAR_WIDTH),
                TRANSPORT_ROW_HEIGHT,
            ),
            egui::Sense::hover(),
        );

        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ts_text = if has_span {
            format_utc_datetime_ms(playhead_utc_ms)
        } else {
            EMPTY_TIMESTAMP.to_owned()
        };
        egui::Frame::NONE
            .fill(palette.plot_bg)
            .stroke(egui::Stroke::new(1.0_f32, palette.grid_line))
            .corner_radius(egui::CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(&mut left_ui, |ui| {
                ui.label(egui::RichText::new(ts_text).monospace().size(11.0).strong());
            });

        let center_width = CENTER_DECK_WIDTH.min(row_rect.width());
        let center_rect = egui::Rect::from_center_size(
            row_rect.center(),
            egui::vec2(center_width, row_rect.height()),
        );
        let mut center_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(center_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        show_center_transport(
            &mut center_ui,
            timeline,
            palette,
            visible,
            day_bounds,
            pending_actions,
        );

        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if right_ui
            .add_enabled(has_span, egui::Button::new("Fit Day"))
            .on_hover_text("Fit viewport to full track day")
            .clicked()
        {
            pending_actions.push(day_bounds.into_action());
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

fn show_center_transport(
    ui: &mut egui::Ui,
    timeline: &model::TimelineViewport,
    palette: &ui::theme::Palette,
    visible: TimeRange,
    day_bounds: TimeRange,
    pending_actions: &mut Vec<action::Action>,
) {
    let has_span = day_bounds.is_non_empty();
    let step_ms = (visible.span() / STEP_VIEWPORT_DIVISOR).max(MIN_STEP_MS);

    egui::ComboBox::from_id_salt("daqviewer_window_span")
        .selected_text(format_span_label(visible.span()))
        .width(SPAN_COMBO_WIDTH)
        .show_ui(ui, |ui| {
            for (label, preset_ms) in SPAN_PRESETS {
                let selected = (visible.span() - preset_ms).abs() < 500;
                if ui.selectable_label(selected, label).clicked() && has_span {
                    let range =
                        TimeRange::centered_on(timeline.playhead_utc_ms, preset_ms, day_bounds);
                    pending_actions.push(range.into_action());
                }
            }
            if ui.selectable_label(false, "Fit Day").clicked() && has_span {
                pending_actions.push(day_bounds.into_action());
            }
        });

    if icon_button(
        ui,
        has_span,
        "⏮",
        11.0,
        SKIP_BUTTON_SIZE,
        "Jump to viewport start",
    ) {
        pending_actions.push(action::Action::SetPlayhead(visible.start));
    }

    if icon_button(
        ui,
        has_span,
        "‹",
        16.0,
        STEP_BUTTON_SIZE,
        "Step playhead backward",
    ) {
        let target = timeline.playhead_utc_ms.saturating_sub(step_ms);
        pending_actions.push(action::Action::SetPlayhead(target));
    }

    let play_resp = ui
        .add_enabled(
            has_span,
            egui::Button::new("")
                .min_size(PLAY_BUTTON_SIZE)
                .fill(palette.accent.gamma_multiply(PLAY_FILL_ALPHA))
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    palette.accent.gamma_multiply(PLAY_STROKE_ALPHA),
                ))
                .corner_radius(3.0),
        )
        .on_hover_text(if timeline.playing { "Pause" } else { "Play" });
    paint_play_icon(ui, play_resp.rect, timeline.playing, palette.axis_text);
    if play_resp.clicked() {
        pending_actions.push(action::Action::SetPlaying(!timeline.playing));
    }

    if icon_button(
        ui,
        has_span,
        "›",
        16.0,
        STEP_BUTTON_SIZE,
        "Step playhead forward",
    ) {
        let target = timeline.playhead_utc_ms.saturating_add(step_ms);
        pending_actions.push(action::Action::SetPlayhead(target));
    }

    if icon_button(
        ui,
        has_span,
        "⏭",
        11.0,
        SKIP_BUTTON_SIZE,
        "Jump to viewport end",
    ) {
        pending_actions.push(action::Action::SetPlayhead(visible.end));
    }

    egui::ComboBox::from_id_salt("daqviewer_playback_rate")
        .selected_text(format_rate_label(timeline.playback_rate))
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
}

fn icon_button(
    ui: &mut egui::Ui,
    enabled: bool,
    glyph: &str,
    font_size: f32,
    size: egui::Vec2,
    tooltip: &str,
) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(glyph).size(font_size))
            .frame(false)
            .min_size(size),
    )
    .on_hover_text(tooltip)
    .clicked()
}

fn paint_play_icon(ui: &egui::Ui, rect: egui::Rect, playing: bool, color: egui::Color32) {
    let center = rect.center();
    if playing {
        for dx in [-2.5_f32, 2.5_f32] {
            ui.painter().rect_filled(
                egui::Rect::from_center_size(center + egui::vec2(dx, 0.0), egui::vec2(2.0, 9.0)),
                0.0,
                color,
            );
        }
    } else {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                center + egui::vec2(-3.0, -4.5),
                center + egui::vec2(4.0, 0.0),
                center + egui::vec2(-3.0, 4.5),
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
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
    match drag.kind {
        DragKind::ResizeLeft => {
            let max_start = (drag.initial.end - MIN_VIEWPORT_SPAN_MS).max(bounds.start);
            let start = pointer_utc_ms.clamp(bounds.start, max_start);
            TimeRange {
                start,
                end: drag.initial.end.clamp(start, bounds.end),
            }
        }
        DragKind::ResizeRight => {
            let min_end = (drag.initial.start + MIN_VIEWPORT_SPAN_MS).min(bounds.end);
            let end = pointer_utc_ms.clamp(min_end, bounds.end);
            TimeRange {
                start: drag.initial.start.clamp(bounds.start, end),
                end,
            }
        }
        DragKind::PanWindow => {
            let span = drag
                .initial
                .span()
                .clamp(MIN_VIEWPORT_SPAN_MS, bounds.span());
            let delta = pointer_utc_ms - drag.anchor_utc_ms;
            TimeRange::clamped_window(drag.initial.start + delta, span, bounds)
        }
        DragKind::ScrubPlayhead => {
            if drag.initial.contains(pointer_utc_ms) {
                drag.initial
            } else {
                TimeRange::centered_on(pointer_utc_ms, drag.initial.span(), bounds)
            }
        }
    }
}

fn zoom_viewport_around(
    visible: TimeRange,
    anchor_utc_ms: i64,
    scale: f64,
    bounds: TimeRange,
) -> TimeRange {
    let day_span = bounds.span();
    let current_span = visible.span().clamp(MIN_VIEWPORT_SPAN_MS, day_span);
    let target_span = ((current_span as f64) * scale)
        .round()
        .clamp(MIN_VIEWPORT_SPAN_MS as f64, day_span as f64) as i64;

    let anchor_ratio =
        ((anchor_utc_ms - visible.start) as f64 / current_span as f64).clamp(0.0, 1.0);
    let ideal_start = anchor_utc_ms - ((target_span as f64) * anchor_ratio).round() as i64;
    TimeRange::clamped_window(ideal_start, target_span, bounds)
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

fn format_utc_datetime_ms(utc_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(utc_ms)
        .map(|dt| dt.format("%Y-%m-%d  %H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| EMPTY_TIMESTAMP.to_owned())
}

fn format_span_label(span_ms: i64) -> String {
    let ms = span_ms.max(0);
    if ms < 60_000 {
        if ms % 1_000 == 0 {
            format!("{}s", ms / 1_000)
        } else {
            format!("{:.1}s", ms as f64 / 1_000.0)
        }
    } else if ms < 3_600_000 {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1_000;
        if secs == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m{secs:02}s")
        }
    } else {
        let hours = ms / 3_600_000;
        let mins = (ms % 3_600_000) / 60_000;
        format!("{hours}h{mins:02}m")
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
mod tests;
