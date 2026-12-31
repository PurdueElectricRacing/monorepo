pub(crate) mod style;

use crate::{action, model, pane, panes, ui};
use std::fmt;

const ROW_HEIGHT: f32 = 24.0;
const ROW_SPACING: f32 = 2.0;
const LABEL_COL_FRACTION: f32 = 0.30;
const MIN_LABEL_COL_WIDTH: f32 = 120.0;
const MAX_LABEL_COL_WIDTH: f32 = 240.0;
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
const EPOCH_MS_ONE_DAY: i64 = 86_400_000;

#[derive(Default)]
pub struct StateLaneState {
    picker: ui::signal_picker::SignalPicker,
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

#[derive(Clone, Copy)]
struct StripWindow {
    start_ms: i64,
    end_ms: i64,
    span_ms: f64,
    playhead_ms: i64,
}

impl StripWindow {
    fn from_timeline(timeline: &model::TimelineViewport) -> Self {
        let start_ms = timeline.start_utc_ms;
        let end_ms = timeline.end_utc_ms.max(start_ms.saturating_add(1));
        Self {
            start_ms,
            end_ms,
            span_ms: (end_ms.saturating_sub(start_ms)).max(1) as f64,
            playhead_ms: timeline.playhead_utc_ms,
        }
    }

    fn time_to_x(self, rect: egui::Rect, t_ms: i64) -> f32 {
        let frac = ((t_ms.saturating_sub(self.start_ms)) as f64 / self.span_ms).clamp(0.0, 1.0);
        rect.left() + frac as f32 * rect.width()
    }
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    channels: &[action::ChannelSpec],
    state: &mut StateLaneState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let lod = daqcore::query::LodSelection::Forced(daqcore::series::LodTier::Discrete);
    let lanes: Vec<_> = channels
        .iter()
        .map(|spec| QueriedLane {
            spec,
            result: ctx.query_signal(&spec.signal, lod),
            fault_priority: ctx.resolve_fault_priority(&spec.signal),
        })
        .collect();

    show_header(ui, tile_id, channels, &lanes, state, ctx);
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

    show_lanes(ui, tile_id, &lanes, ctx);
}

fn show_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    channels: &[action::ChannelSpec],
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
                if let Some(channel) = state.picker.show_discrete_popup(
                    ui,
                    &add_button,
                    ("state_lane_picker", tile_id),
                    ctx.partitions,
                    &ctx.query_engine.superdbcs,
                ) && !channels
                    .iter()
                    .any(|existing| existing.signal == channel.signal)
                {
                    ctx.pending_actions.push(action::Action::AddTrace {
                        pane_id: tile_id,
                        channel,
                    });
                }

                panes::show_options_menu(ui, |ui| {
                    if ui
                        .add_enabled(!channels.is_empty(), egui::Button::new("Clear All Lanes"))
                        .clicked()
                    {
                        for channel_idx in (0..channels.len()).rev() {
                            ctx.pending_actions.push(action::Action::RemoveTrace {
                                pane_id: tile_id,
                                channel_idx,
                            });
                        }
                        ui.close();
                    }
                });

                ctx.show_tile_load_status(ui, lanes.iter().map(|lane| &lane.result));
            });
        });
}

fn show_lanes(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    lanes: &[QueriedLane<'_>],
    ctx: &mut pane::PaneContext<'_>,
) {
    let window = StripWindow::from_timeline(ctx.timeline);
    let palette = ctx.theme.palette();

    let avail_w = ui
        .available_width()
        .max(MIN_LABEL_COL_WIDTH + MIN_STRIP_WIDTH);
    let label_col_w =
        (avail_w * LABEL_COL_FRACTION).clamp(MIN_LABEL_COL_WIDTH, MAX_LABEL_COL_WIDTH);

    egui::ScrollArea::vertical()
        .id_salt(("state_lane_scroll", tile_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (idx, lane) in lanes.iter().enumerate() {
                let intervals = match &lane.result.series {
                    Some(daqcore::series::SignalSeries::Discrete(ivs)) => ivs.as_slice(),
                    _ => &[],
                };
                let active = style::active_interval_at(intervals, window.playhead_ms);

                ui.horizontal(|ui| {
                    show_lane_label(ui, tile_id, idx, lane, active, label_col_w, ctx);
                    show_lane_strip(ui, intervals, lane.fault_priority, window, palette);
                });
                ui.add_space(ROW_SPACING);
            }

            show_time_ruler(ui, label_col_w, window, palette);
        });
}

fn show_lane_label(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    idx: usize,
    lane: &QueriedLane<'_>,
    active: Option<&daqcore::series::DiscreteInterval>,
    label_col_w: f32,
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();
    let (label_rect, _) =
        ui.allocate_exact_size(egui::vec2(label_col_w, ROW_HEIGHT), egui::Sense::hover());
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
            pane_id: tile_id,
            channel_idx: idx,
        });
    }

    let badge = active.map(|iv| {
        let resolved = style::resolve_label(iv, lane.fault_priority);
        let color = style::interval_color(&resolved, iv.raw_int, lane.fault_priority, palette);
        (resolved, color)
    });

    let title_resp =
        label_ui.add(egui::Label::new(egui::RichText::new(sig_name).strong().small()).truncate());

    let mut hover_lines = vec![sig_name.to_owned()];
    if let Some(priority) = lane.fault_priority {
        hover_lines.push(format!("Fault severity: {}", style::fault_badge(priority)));
    }
    if let Some((badge_text, _)) = &badge {
        hover_lines.push(format!("At playhead: {badge_text}"));
    }
    title_resp.on_hover_text(hover_lines.join("\n"));

    if let Some((badge_text, badge_color)) = &badge {
        label_ui.colored_label(
            *badge_color,
            egui::RichText::new(format!("[{badge_text}]")).small(),
        );
    }
}

fn show_lane_strip(
    ui: &mut egui::Ui,
    intervals: &[daqcore::series::DiscreteInterval],
    fault_priority: Option<daqcore::superdbc::message::FaultPriority>,
    window: StripWindow,
    palette: &ui::theme::Palette,
) {
    let strip_w = ui.available_width().max(MIN_STRIP_WIDTH);
    let (strip_rect, _) =
        ui.allocate_exact_size(egui::vec2(strip_w, ROW_HEIGHT), egui::Sense::hover());
    let painter = ui.painter_at(strip_rect);
    painter.rect_filled(strip_rect, STRIP_CORNER_RADIUS, palette.faint_bg);
    painter.rect_stroke(
        strip_rect,
        STRIP_CORNER_RADIUS,
        egui::Stroke::new(BAR_STROKE_WIDTH, palette.grid_line),
        egui::StrokeKind::Inside,
    );

    for iv in intervals {
        if iv.end_utc_ms < window.start_ms || iv.start_utc_ms > window.end_ms {
            continue;
        }
        let x0 = window.time_to_x(strip_rect, iv.start_utc_ms);
        let x1 = window
            .time_to_x(strip_rect, iv.end_utc_ms)
            .max(x0 + MIN_BAR_WIDTH)
            .min(strip_rect.right());
        let bar_rect = egui::Rect::from_min_max(
            egui::pos2(x0, strip_rect.top() + BAR_VERTICAL_INSET),
            egui::pos2(x1, strip_rect.bottom() - BAR_VERTICAL_INSET),
        );

        let label = style::resolve_label(iv, fault_priority);
        let fill = style::interval_color(&label, iv.raw_int, fault_priority, palette);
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
                    &label,
                    egui::FontId::proportional(BAR_FONT_SIZE),
                    style::bar_text_color(fill),
                );
        }
    }

    if window.playhead_ms >= window.start_ms && window.playhead_ms <= window.end_ms {
        let px = window.time_to_x(strip_rect, window.playhead_ms);
        painter.line_segment(
            [
                egui::pos2(px, strip_rect.top()),
                egui::pos2(px, strip_rect.bottom()),
            ],
            egui::Stroke::new(PLAYHEAD_WIDTH, palette.playhead),
        );
    }
}

fn show_time_ruler(
    ui: &mut egui::Ui,
    label_col_w: f32,
    window: StripWindow,
    palette: &ui::theme::Palette,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(egui::vec2(label_col_w, RULER_HEIGHT), egui::Sense::hover());
        let strip_w = ui.available_width().max(MIN_STRIP_WIDTH);
        let (ruler_rect, _) =
            ui.allocate_exact_size(egui::vec2(strip_w, RULER_HEIGHT), egui::Sense::hover());
        let painter = ui.painter_at(ruler_rect);
        let tick_count = ((strip_w / RULER_TICK_SPACING).floor() as usize).clamp(2, 8);
        let step_ms = window.end_ms.saturating_sub(window.start_ms) / tick_count as i64;

        for i in 0..=tick_count {
            let frac = i as f32 / tick_count as f32;
            let x = ruler_rect.left() + frac * ruler_rect.width();
            let t_ms = window
                .start_ms
                .saturating_add((f64::from(frac) * window.span_ms).round() as i64);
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
                format_ruler_tick(window.start_ms, t_ms, step_ms),
                egui::FontId::monospace(RULER_FONT_SIZE),
                palette.muted_text,
            );
        }
    });
}

fn format_ruler_tick(origin_utc_ms: i64, utc_ms: i64, step_ms: i64) -> String {
    if origin_utc_ms >= EPOCH_MS_ONE_DAY
        && let Some(dt) = chrono::DateTime::from_timestamp_millis(utc_ms)
    {
        return if step_ms < 1_000 {
            dt.format("%H:%M:%S%.3f").to_string()
        } else {
            dt.format("%H:%M:%S").to_string()
        };
    }

    let rel_s = (utc_ms.saturating_sub(origin_utc_ms)) as f64 / 1_000.0;
    if step_ms >= 1_000 {
        format!("{rel_s:.0}s")
    } else if step_ms >= 100 {
        format!("{rel_s:.1}s")
    } else {
        format!("{rel_s:.2}s")
    }
}
