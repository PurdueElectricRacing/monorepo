mod interaction;
#[cfg(test)]
mod tests;

use crate::{action, model, pane, panes, ui};
use std::{borrow, fmt, iter, num};

const ROW_HEIGHT: f32 = 24.0;
const ROW_SPACING: f32 = 2.0;
const LABEL_COL_FRACTION: f32 = 0.34;
const MIN_LABEL_COL_WIDTH: f32 = 160.0;
const MAX_LABEL_COL_WIDTH: f32 = 300.0;
const MIN_STRIP_WIDTH: f32 = 40.0;
const STRIP_CORNER_RADIUS: f32 = 3.0;
const BAR_CORNER_RADIUS: f32 = 2.5;
const BAR_VERTICAL_INSET: f32 = 2.0;
const BAR_TEXT_INSET_X: f32 = 4.0;
const BAR_FILL_ALPHA: f32 = 0.88;
const BAR_STROKE_WIDTH: f32 = 0.8;
const BAR_STROKE_ALPHA: u8 = 70;
const MIN_BAR_WIDTH: f32 = 2.0;
const MIN_TEXT_BAR_WIDTH: f32 = 34.0;
const BAR_FONT_SIZE: f32 = 11.0;
const PLAYHEAD_WIDTH: f32 = 1.6;
const RULER_HEIGHT: f32 = 18.0;
const RULER_TICK_SPACING: f32 = 140.0;
const RULER_FONT_SIZE: f32 = 10.0;

#[derive(Default)]
pub struct StateLaneState {
    picker: ui::signal_picker::SignalPicker,
    interaction: interaction::InteractionState,
}

impl fmt::Debug for StateLaneState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StateLaneState").finish_non_exhaustive()
    }
}

struct QueriedLane<'a> {
    spec: &'a action::ChannelSpec,
    result: daqcore::query::QueryResult,
    fault_priority: Option<daqcore::superdbc::message::FaultPriority>,
}

impl QueriedLane<'_> {
    fn intervals(&self) -> &[daqcore::series::DiscreteInterval] {
        match &self.result.series {
            Some(daqcore::series::SignalSeries::Discrete(ivs)) => ivs.as_slice(),
            _ => &[],
        }
    }

    fn occurrences(&self) -> Option<NonEmptyOccurrences<'_>> {
        NonEmptyOccurrences::from_intervals(self.intervals(), self.fault_priority.is_some())
    }
}

#[derive(Clone, Copy)]
struct StripWindow {
    start_ms: i64,
    span_ms: num::NonZeroU64,
    playhead_frac: Option<f32>,
}

impl StripWindow {
    fn from_timeline(timeline: &model::TimelineViewport) -> Self {
        let start_ms = timeline.start_utc_ms;
        let end_ms = timeline.end_utc_ms.max(start_ms.saturating_add(1));
        let span_ms =
            num::NonZeroU64::new(end_ms.abs_diff(start_ms)).unwrap_or(num::NonZeroU64::MIN);
        let playhead_frac = (timeline.playhead_utc_ms >= start_ms
            && timeline.playhead_utc_ms <= end_ms)
            .then(|| {
                (timeline.playhead_utc_ms.abs_diff(start_ms) as f64 / span_ms.get() as f64) as f32
            });
        Self {
            start_ms,
            span_ms,
            playhead_frac,
        }
    }

    fn span_secs(self) -> f64 {
        self.span_ms.get() as f64 / 1_000.0
    }

    fn midpoint_ms(self) -> i64 {
        self.start_ms
            .saturating_add_unsigned(self.span_ms.get() / 2)
    }

    fn x_to_time(self, strip_rect: egui::Rect, x: f32) -> i64 {
        let frac = ((x - strip_rect.left()) / strip_rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
        self.start_ms
            .saturating_add((frac * self.span_ms.get() as f64).round() as i64)
    }

    fn project_bar(
        self,
        strip_rect: egui::Rect,
        iv: &daqcore::series::DiscreteInterval,
    ) -> Option<egui::Rect> {
        let end_ms = self.start_ms.saturating_add_unsigned(self.span_ms.get());
        if iv.end_utc_ms < self.start_ms
            || (iv.end_utc_ms == self.start_ms && iv.start_utc_ms < self.start_ms)
            || iv.start_utc_ms >= end_ms
        {
            return None;
        }
        let clamped_x = |t_ms: i64| {
            let frac = ((t_ms.saturating_sub(self.start_ms)) as f64 / self.span_ms.get() as f64)
                .clamp(0.0, 1.0);
            strip_rect.left() + frac as f32 * strip_rect.width()
        };
        let x0 = clamped_x(iv.start_utc_ms);
        let x1 = clamped_x(iv.end_utc_ms)
            .max(x0 + MIN_BAR_WIDTH)
            .min(strip_rect.right());
        Some(egui::Rect::from_min_max(
            egui::pos2(x0, strip_rect.top() + BAR_VERTICAL_INSET),
            egui::pos2(x1, strip_rect.bottom() - BAR_VERTICAL_INSET),
        ))
    }
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    channels: &[action::ChannelSpec],
    state: &mut StateLaneState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let day_bounds = ctx.timeline.partition_bounds(ctx.partitions);
    let lod = daqcore::query::LodSelection::Forced(daqcore::series::LodTier::Discrete);
    let lanes: Vec<_> = channels
        .iter()
        .map(|spec| QueriedLane {
            spec,
            result: ctx.query_signal_range(&spec.signal, day_bounds.0, day_bounds.1, lod),
            fault_priority: ctx.resolve_fault_priority(&spec.signal),
        })
        .collect();

    show_header(ui, tile_id, &lanes, state, ctx);
    ui.separator();

    if lanes.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                egui::RichText::new("No state or fault lanes added. Click + Lane to add one.")
                    .weak(),
            );
        });
        return;
    }

    show_lanes(ui, tile_id, &lanes, day_bounds, &mut state.interaction, ctx);
}

fn show_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    lanes: &[QueriedLane<'_>],
    state: &mut StateLaneState,
    ctx: &mut pane::PaneContext<'_>,
) {
    egui::ScrollArea::horizontal()
        .id_salt(("state_lane_header", tile_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let add_button = ui
                    .small_button("+ Lane")
                    .on_hover_text("Add a discrete enum or fault state lane");
                if let Some(channel) = state.picker.show_popup(
                    ui,
                    &add_button,
                    ("state_lane_picker", tile_id),
                    ctx.partitions,
                    &ctx.query_engine.superdbcs,
                    ui::signal_picker::SignalFilter::Discrete,
                ) && !lanes.iter().any(|lane| lane.spec.signal == channel.signal)
                {
                    ctx.pending_actions.push(action::Action::AddTrace {
                        pane_id: tile_id,
                        channel,
                    });
                }

                ctx.show_tile_load_status(ui, lanes.iter().map(|lane| &lane.result));
            });
        });
}

#[derive(Clone, Copy)]
struct LaneLayout {
    tile_id: egui_tiles::TileId,
    window: StripWindow,
    day_bounds: (i64, i64),
    active_playhead_ms: Option<i64>,
    label_col_w: f32,
}

fn show_lanes(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    lanes: &[QueriedLane<'_>],
    day_bounds: (i64, i64),
    interaction_state: &mut interaction::InteractionState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let playhead_ms = ctx.timeline.playhead_utc_ms;
    let avail_w = ui
        .available_width()
        .max(MIN_LABEL_COL_WIDTH + MIN_STRIP_WIDTH);
    let layout = LaneLayout {
        tile_id,
        window: StripWindow::from_timeline(ctx.timeline),
        day_bounds,
        active_playhead_ms: ctx
            .partitions
            .iter()
            .any(|part| part.start_utc_ms <= playhead_ms && playhead_ms <= part.end_utc_ms)
            .then_some(playhead_ms),
        label_col_w: (avail_w * LABEL_COL_FRACTION).clamp(MIN_LABEL_COL_WIDTH, MAX_LABEL_COL_WIDTH),
    };

    egui::ScrollArea::vertical()
        .id_salt(("state_lane_scroll", tile_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (idx, lane) in lanes.iter().enumerate() {
                ui.horizontal(|ui| {
                    show_lane_label(ui, idx, lane, &layout, ctx);
                    show_lane_strip(ui, idx, lane, &layout, interaction_state, ctx);
                });
                ui.add_space(ROW_SPACING);
            }

            show_time_ruler(ui, &layout, ctx.theme.palette());
        });
}

fn show_lane_label(
    ui: &mut egui::Ui,
    idx: usize,
    lane: &QueriedLane<'_>,
    layout: &LaneLayout,
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();
    let (label_rect, _) = ui.allocate_exact_size(
        egui::vec2(layout.label_col_w, ROW_HEIGHT),
        egui::Sense::hover(),
    );
    let mut label_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(label_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    label_ui.set_clip_rect(label_rect.intersect(ui.clip_rect()));

    let sig_name = lane.spec.signal.as_str();
    if label_ui
        .small_button("×")
        .on_hover_text(format!("Remove {sig_name}"))
        .clicked()
    {
        ctx.pending_actions.push(action::Action::RemoveTrace {
            pane_id: layout.tile_id,
            channel_idx: idx,
        });
    }

    let occs = lane.occurrences();
    let playhead_ms = ctx.timeline.playhead_utc_ms;
    let badge = layout
        .active_playhead_ms
        .and_then(|utc_ms| active_interval_at(lane.intervals(), utc_ms))
        .map(|iv| {
            let resolved = resolve_label(iv);
            let color = interval_color(iv.raw_int, lane.fault_priority, palette);
            (resolved, color)
        });

    label_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let active_nav = occs
            .as_ref()
            .filter(|_| !ui::overlay::blocks_canvas_input(ui.ctx()));
        if ui
            .add_enabled(active_nav.is_some(), egui::Button::new("▶").small())
            .on_hover_text("Jump to next occurrence")
            .clicked()
            && let Some(nav) = active_nav
        {
            interaction::jump_to_occurrence(
                nav.next(playhead_ms),
                layout.day_bounds,
                ctx.timeline,
                ctx.pending_actions,
            );
        }

        let counter = occs
            .as_ref()
            .map_or_else(|| "0/0".to_owned(), |nav| nav.counter(playhead_ms));
        ui.label(egui::RichText::new(counter).monospace().small().weak());

        if ui
            .add_enabled(active_nav.is_some(), egui::Button::new("◀").small())
            .on_hover_text("Jump to previous occurrence")
            .clicked()
            && let Some(nav) = active_nav
        {
            interaction::jump_to_occurrence(
                nav.prev(playhead_ms),
                layout.day_bounds,
                ctx.timeline,
                ctx.pending_actions,
            );
        }

        if let Some((badge_text, badge_color)) = &badge {
            ui.colored_label(
                *badge_color,
                egui::RichText::new(format!("[{badge_text}]")).small(),
            );
        }

        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let title_resp =
                ui.add(egui::Label::new(egui::RichText::new(sig_name).strong().small()).truncate());
            title_resp.on_hover_ui(|ui| {
                ui.label(sig_name);
                if let Some(priority) = lane.fault_priority {
                    ui.label(format!("Fault severity: {}", fault_badge(priority)));
                }
                if let Some((badge_text, _)) = &badge {
                    ui.label(format!("At playhead: {badge_text}"));
                }
                ui.label(format!(
                    "Occurrences in day: {}",
                    occs.as_ref().map_or(0, NonEmptyOccurrences::len)
                ));
            });
        });
    });
}

fn show_lane_strip(
    ui: &mut egui::Ui,
    lane_idx: usize,
    lane: &QueriedLane<'_>,
    layout: &LaneLayout,
    interaction_state: &mut interaction::InteractionState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();
    let strip_w = ui.available_width().max(MIN_STRIP_WIDTH);
    let (strip_rect, strip_resp) = ui.allocate_exact_size(
        egui::vec2(strip_w, ROW_HEIGHT),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(strip_rect);
    painter.rect_filled(strip_rect, STRIP_CORNER_RADIUS, palette.faint_bg);
    painter.rect_stroke(
        strip_rect,
        STRIP_CORNER_RADIUS,
        egui::Stroke::new(BAR_STROKE_WIDTH, palette.grid_line),
        egui::StrokeKind::Inside,
    );

    for iv in lane.intervals() {
        let Some(bar_rect) = layout.window.project_bar(strip_rect, iv) else {
            continue;
        };

        let label = resolve_label(iv);
        let fill = interval_color(iv.raw_int, lane.fault_priority, palette);
        painter.rect_filled(
            bar_rect,
            BAR_CORNER_RADIUS,
            fill.gamma_multiply(BAR_FILL_ALPHA),
        );
        painter.rect_stroke(
            bar_rect,
            BAR_CORNER_RADIUS,
            egui::Stroke::new(
                BAR_STROKE_WIDTH,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, BAR_STROKE_ALPHA),
            ),
            egui::StrokeKind::Inside,
        );

        if bar_rect.width() >= MIN_TEXT_BAR_WIDTH {
            let text_clip = bar_rect.shrink2(egui::vec2(BAR_TEXT_INSET_X, 1.0));
            painter
                .with_clip_rect(text_clip.intersect(strip_rect))
                .text(
                    text_clip.left_center(),
                    egui::Align2::LEFT_CENTER,
                    label.as_ref(),
                    egui::FontId::proportional(BAR_FONT_SIZE),
                    bar_text_color(fill),
                );
        }
    }

    if let Some(frac) = layout.window.playhead_frac {
        let px = strip_rect.left() + frac * strip_rect.width();
        painter.line_segment(
            [
                egui::pos2(px, strip_rect.top()),
                egui::pos2(px, strip_rect.bottom()),
            ],
            egui::Stroke::new(PLAYHEAD_WIDTH, palette.playhead),
        );
    }

    interaction::handle_strip_input(
        ui,
        lane_idx,
        lane,
        strip_resp,
        layout,
        interaction_state,
        ctx,
    );
}

fn show_time_ruler(ui: &mut egui::Ui, layout: &LaneLayout, palette: &ui::theme::Palette) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(
            egui::vec2(layout.label_col_w, RULER_HEIGHT),
            egui::Sense::hover(),
        );
        let strip_w = ui.available_width().max(MIN_STRIP_WIDTH);
        let (ruler_rect, _) =
            ui.allocate_exact_size(egui::vec2(strip_w, RULER_HEIGHT), egui::Sense::hover());
        let painter = ui.painter_at(ruler_rect);
        let tick_count = ((strip_w / RULER_TICK_SPACING).floor() as usize).clamp(2, 8);
        let span_secs = layout.window.span_secs();
        let step_secs = span_secs / tick_count as f64;

        for i in 0..=tick_count {
            let frac = i as f32 / tick_count as f32;
            let x = ruler_rect.left() + frac * ruler_rect.width();
            let rel_secs = f64::from(frac) * span_secs;
            let align = if i == 0 {
                egui::Align2::LEFT_TOP
            } else if i == tick_count {
                egui::Align2::RIGHT_TOP
            } else {
                egui::Align2::CENTER_TOP
            };
            painter.text(
                egui::pos2(x, ruler_rect.top() + 2.0),
                align,
                panes::format_time_tick(layout.window.start_ms, rel_secs, step_secs),
                egui::FontId::monospace(RULER_FONT_SIZE),
                palette.muted_text,
            );
        }
    });
}

struct NonEmptyOccurrences<'a> {
    first: &'a daqcore::series::DiscreteInterval,
    rest: Vec<&'a daqcore::series::DiscreteInterval>,
}

impl<'a> NonEmptyOccurrences<'a> {
    fn from_intervals(
        intervals: &'a [daqcore::series::DiscreteInterval],
        is_fault: bool,
    ) -> Option<Self> {
        let mut iter = intervals.iter().filter(|iv| !is_fault || iv.raw_int != 0);
        let first = iter.next()?;
        Some(Self {
            first,
            rest: iter.collect(),
        })
    }

    fn len(&self) -> usize {
        1 + self.rest.len()
    }

    fn get(&self, idx: usize) -> &'a daqcore::series::DiscreteInterval {
        if idx == 0 {
            self.first
        } else {
            self.rest[idx - 1]
        }
    }

    fn last(&self) -> &'a daqcore::series::DiscreteInterval {
        self.rest.last().copied().unwrap_or(self.first)
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = &'a daqcore::series::DiscreteInterval> + '_ {
        iter::once(self.first).chain(self.rest.iter().copied())
    }

    fn current_index(&self, playhead_ms: i64) -> Option<usize> {
        let contains = |iv: &daqcore::series::DiscreteInterval| {
            iv.start_utc_ms <= playhead_ms && playhead_ms <= iv.end_utc_ms
        };
        self.rest
            .iter()
            .rposition(|iv| contains(iv))
            .map(|i| i + 1)
            .or_else(|| contains(self.first).then_some(0))
    }

    fn counter(&self, playhead_ms: i64) -> String {
        let total = self.len();
        match self.current_index(playhead_ms) {
            Some(idx) => format!("{}/{total}", idx + 1),
            None => format!("-/{total}"),
        }
    }

    fn prev(&self, playhead_ms: i64) -> &'a daqcore::series::DiscreteInterval {
        if let Some(idx) = self.current_index(playhead_ms) {
            return self.get((idx + self.len() - 1) % self.len());
        }
        self.iter()
            .rfind(|iv| iv.start_utc_ms < playhead_ms)
            .unwrap_or_else(|| self.last())
    }

    fn next(&self, playhead_ms: i64) -> &'a daqcore::series::DiscreteInterval {
        if let Some(idx) = self.current_index(playhead_ms) {
            return self.get((idx + 1) % self.len());
        }
        self.iter()
            .find(|iv| iv.start_utc_ms > playhead_ms)
            .unwrap_or(self.first)
    }
}

fn fault_badge(priority: daqcore::superdbc::message::FaultPriority) -> &'static str {
    match priority {
        daqcore::superdbc::message::FaultPriority::Warning => "WARN",
        daqcore::superdbc::message::FaultPriority::Error => "ERROR",
        daqcore::superdbc::message::FaultPriority::Fatal => "FATAL",
    }
}

fn fault_color(
    priority: daqcore::superdbc::message::FaultPriority,
    palette: &ui::theme::Palette,
) -> egui::Color32 {
    match priority {
        daqcore::superdbc::message::FaultPriority::Warning => palette.fault_warn,
        daqcore::superdbc::message::FaultPriority::Error => palette.fault_error,
        daqcore::superdbc::message::FaultPriority::Fatal => palette.fault_critical,
    }
}

fn resolve_label(interval: &daqcore::series::DiscreteInterval) -> borrow::Cow<'_, str> {
    if !interval.label.is_empty()
        && !interval
            .label
            .starts_with(daqcore::ingest::states::UNKNOWN_LABEL_PREFIX)
    {
        borrow::Cow::Borrowed(&interval.label)
    } else {
        borrow::Cow::Owned(interval.raw_int.to_string())
    }
}

fn interval_color(
    raw_int: i64,
    fault_priority: Option<daqcore::superdbc::message::FaultPriority>,
    palette: &ui::theme::Palette,
) -> egui::Color32 {
    match fault_priority {
        Some(_) if raw_int == 0 => palette.muted_text,
        Some(priority) => fault_color(priority, palette),
        None => palette.trace_color(raw_int.unsigned_abs() as usize),
    }
}

fn active_interval_at(
    intervals: &[daqcore::series::DiscreteInterval],
    utc_ms: i64,
) -> Option<&daqcore::series::DiscreteInterval> {
    intervals
        .iter()
        .rfind(|iv| iv.start_utc_ms <= utc_ms && utc_ms <= iv.end_utc_ms)
}

/// Choose dark or light foreground text for readable contrast against a filled state bar.
fn bar_text_color(fill: egui::Color32) -> egui::Color32 {
    let luminance =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if luminance > 165.0 {
        egui::Color32::from_rgb(15, 23, 42)
    } else {
        egui::Color32::WHITE
    }
}
