mod axes;
mod interaction;

use crate::{action, pane, ui};
use std::{collections::HashSet, fmt};

const ENVELOPE_FILL_ALPHA: f32 = 0.18;
const TRACE_WIDTH: f32 = 1.6;
const PLAYHEAD_WIDTH: f32 = 1.5;
const PLAYHEAD_DOT_RADIUS: f32 = 3.8;
const PLAYHEAD_HANDLE_HALF_W: f32 = 5.0;
const PLAYHEAD_HANDLE_HEIGHT: f32 = 7.0;
const EPOCH_MS_ONE_DAY: i64 = 86_400_000;
const PLAYHEAD_READOUT_MAX_GAP_MS: u64 = 2_000;
const PICKER_WIDTH: f32 = 260.0;
const PICKER_MAX_HEIGHT: f32 = 260.0;
const SWATCH_SIZE: egui::Vec2 = egui::vec2(14.0, 10.0);
const EYE_BUTTON_SIZE: egui::Vec2 = egui::vec2(14.0, 14.0);
const COMPACT_Y_HEIGHT: f32 = 180.0;
const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;
const DIMMED_TRACE_ALPHA: f32 = 0.22;
const HIDDEN_SWATCH_ALPHA: f32 = 0.35;
const PILL_BORDER_ALPHA: f32 = 0.55;

/// X-axis coordinate projection seam so future lap-distance overlays do not rewrite LinePlot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisDomain {
    TimeUtcMs { origin_utc_ms: i64 },
}

impl AxisDomain {
    pub fn project_ms(self, utc_ms: i64) -> f64 {
        match self {
            Self::TimeUtcMs { origin_utc_ms } => {
                (utc_ms.saturating_sub(origin_utc_ms)) as f64 / 1_000.0
            }
        }
    }

    pub fn unproject_x(self, x: f64) -> i64 {
        match self {
            Self::TimeUtcMs { origin_utc_ms } => {
                origin_utc_ms.saturating_add((x * 1_000.0).round() as i64)
            }
        }
    }
}

#[derive(Default)]
pub struct LinePlotState {
    picker: ui::signal_picker::SignalPicker,
    hidden_traces: HashSet<daqcore::query::SignalRef>,
    hovered_trace: Option<usize>,
    interaction: interaction::InteractionState,
}

impl fmt::Debug for LinePlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinePlotState").finish_non_exhaustive()
    }
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    ctx: &mut pane::PaneContext<'_>,
) {
    if let Some(state) = ctx.line_plot_states.get_mut(&tile_id) {
        state
            .hidden_traces
            .retain(|sig| traces.iter().any(|trace| trace.signal == *sig));
    }

    let queried: Vec<_> = traces
        .iter()
        .map(|trace| ctx.query_signal(&trace.signal, daqcore::query::LodSelection::Auto))
        .collect();

    show_trace_header(ui, tile_id, traces, &queried, ctx);
    ui.separator();
    show_plot(ui, tile_id, traces, &queried, ctx);
}

fn show_plot(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    queried: &[daqcore::query::QueryResult],
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();
    let blocked = ui::overlay::blocks_canvas_input(ui.ctx());
    let domain = AxisDomain::TimeUtcMs {
        origin_utc_ms: ctx.timeline.start_utc_ms,
    };
    let span_ms = ctx
        .timeline
        .end_utc_ms
        .saturating_sub(ctx.timeline.start_utc_ms);
    let span_s = (span_ms.max(1) as f64) / 1_000.0;

    let state = ctx.line_plot_states.entry(tile_id).or_default();
    let y_layout = axes::YAxisLayout::build(
        traces,
        queried,
        &state.hidden_traces,
        ctx.timeline,
        ctx.partitions,
        &ctx.query_engine.superdbcs,
    );
    let compact_y = ui.available_height() < COMPACT_Y_HEIGHT;
    let x_axis = egui_plot::AxisHints::new_x()
        .formatter(move |mark, _| format_x_tick(domain, mark.value, mark.step_size));

    // egui_plot derives grid strokes and axis tick colors from override_text_color;
    // keep them subdued so explicit trace and envelope colors stand out.
    let plot_response = ui
        .scope(|ui| {
            ui.visuals_mut().override_text_color =
                Some(palette.muted_text.gamma_multiply(PLOT_GRID_TEXT_ALPHA));

            egui_plot::Plot::new(("line_plot", tile_id))
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .allow_double_click_reset(false)
                .show_axes([true, true])
                .show_grid([true, true])
                .show_x(!blocked)
                .show_y(!blocked && !y_layout.is_multi_unit())
                .custom_x_axes(vec![x_axis])
                .custom_y_axes(y_layout.axis_hints(compact_y))
                .show(ui, |plot_ui| {
                    plot_ui.set_plot_bounds_x(0.0..=span_s);
                    plot_ui
                        .set_plot_bounds_y(y_layout.primary_bounds.0..=y_layout.primary_bounds.1);

                    for (idx, (trace, result)) in traces.iter().zip(queried).enumerate() {
                        if state.hidden_traces.contains(&trace.signal) {
                            continue;
                        }
                        let Some(series) = &result.series else {
                            continue;
                        };
                        let color = palette
                            .trace_color(idx)
                            .gamma_multiply(focus_alpha(state.hovered_trace, idx));
                        let style = if trace.dashed {
                            egui_plot::LineStyle::dashed_dense()
                        } else {
                            egui_plot::LineStyle::Solid
                        };
                        let label = signal_ref_label(&trace.signal);
                        let transform = y_layout.transform_for_trace(idx);
                        draw_series(plot_ui, series, domain, transform, label, color, style);
                    }

                    interaction::handle_plot_input(
                        plot_ui,
                        &mut state.interaction,
                        domain,
                        ctx.timeline,
                        ctx.partitions,
                        palette,
                        ctx.pending_actions,
                    );

                    if span_ms > 0 {
                        let playhead_x = domain.project_ms(ctx.timeline.playhead_utc_ms);
                        plot_ui.vline(
                            egui_plot::VLine::new("playhead", playhead_x)
                                .color(palette.playhead)
                                .width(PLAYHEAD_WIDTH)
                                .allow_hover(false),
                        );
                    }
                })
        })
        .inner;

    let selection = state.interaction.selection;
    let frame = *plot_response.transform.frame();
    if span_ms > 0 {
        draw_playhead_markers(
            ui,
            tile_id,
            &plot_response.transform,
            traces,
            queried,
            &y_layout,
            ctx,
        );
    }
    if let Some(selection) = selection
        && let Some(state) = ctx.line_plot_states.get(&tile_id)
    {
        interaction::draw_selection_stats_overlay(
            ui,
            frame,
            selection,
            traces,
            queried,
            &state.hidden_traces,
            ctx,
        );
    }
}

fn draw_playhead_markers(
    ui: &egui::Ui,
    tile_id: egui_tiles::TileId,
    transform: &egui_plot::PlotTransform,
    traces: &[action::ChannelSpec],
    queried: &[daqcore::query::QueryResult],
    y_layout: &axes::YAxisLayout,
    ctx: &pane::PaneContext<'_>,
) {
    let Some(state) = ctx.line_plot_states.get(&tile_id) else {
        return;
    };
    let domain = AxisDomain::TimeUtcMs {
        origin_utc_ms: ctx.timeline.start_utc_ms,
    };
    let span_s = ctx
        .timeline
        .end_utc_ms
        .saturating_sub(ctx.timeline.start_utc_ms) as f64
        / 1_000.0;
    let playhead_x = domain.project_ms(ctx.timeline.playhead_utc_ms);
    if !(0.0..=span_s).contains(&playhead_x) {
        return;
    }

    let frame = *transform.frame();
    let painter = ui.painter_at(frame);
    let palette = ctx.theme.palette();
    let playhead = ctx.timeline.playhead_utc_ms;
    let has_active_part = ctx
        .partitions
        .iter()
        .any(|part| part.start_utc_ms <= playhead && playhead <= part.end_utc_ms);

    if has_active_part {
        for (idx, (trace, result)) in traces.iter().zip(queried).enumerate() {
            if state.hidden_traces.contains(&trace.signal) {
                continue;
            }
            let Some(val) = result
                .series
                .as_ref()
                .and_then(|series| sample_at_utc_ms(series, playhead))
            else {
                continue;
            };
            let y_plot = y_layout.transform_for_trace(idx).phys_to_plot(val);
            let pos = transform.position_from_point(&egui_plot::PlotPoint::new(playhead_x, y_plot));
            if frame.expand(2.0).contains(pos) {
                let color = palette
                    .trace_color(idx)
                    .gamma_multiply(focus_alpha(state.hovered_trace, idx));
                painter.circle_filled(pos, PLAYHEAD_DOT_RADIUS, color);
                painter.circle_stroke(
                    pos,
                    PLAYHEAD_DOT_RADIUS + 0.6,
                    egui::Stroke::new(1.4_f32, palette.playhead),
                );
            }
        }
    }

    let screen_x = transform
        .position_from_point(&egui_plot::PlotPoint::new(playhead_x, 0.0))
        .x
        .clamp(frame.left() + 1.5, frame.right() - 1.5);
    if screen_x <= frame.left() + 4.0 || screen_x >= frame.right() - 4.0 {
        painter.line_segment(
            [
                egui::pos2(screen_x, frame.top()),
                egui::pos2(screen_x, frame.bottom()),
            ],
            egui::Stroke::new(PLAYHEAD_WIDTH, palette.playhead),
        );
    }
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(screen_x - PLAYHEAD_HANDLE_HALF_W, frame.top()),
            egui::pos2(screen_x + PLAYHEAD_HANDLE_HALF_W, frame.top()),
            egui::pos2(screen_x, frame.top() + PLAYHEAD_HANDLE_HEIGHT),
        ],
        palette.playhead,
        egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(150)),
    ));
}

fn show_trace_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    queried: &[daqcore::query::QueryResult],
    ctx: &mut pane::PaneContext<'_>,
) {
    let loading = queried.iter().any(|res| {
        res.missing_tiles
            .iter()
            .any(|key| ctx.in_flight_tiles.contains(key))
    });
    let has_failed = queried.iter().any(|res| {
        res.missing_tiles
            .iter()
            .any(|key| ctx.failed_tiles.contains_key(key))
    });

    let mut hovered_trace = None;
    egui::ScrollArea::horizontal()
        .id_salt(("line_plot_header", tile_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                show_add_trace_button(ui, tile_id, ctx);

                for (idx, (trace, result)) in traces.iter().zip(queried).enumerate() {
                    if show_trace_chip(ui, tile_id, idx, trace, result, ctx) {
                        hovered_trace = Some(idx);
                    }
                }

                if loading {
                    ui.label(egui::RichText::new("Loading...").italics().small().weak());
                }
                if has_failed {
                    ui.label(
                        egui::RichText::new("Tile load failed")
                            .italics()
                            .small()
                            .color(ctx.theme.palette().fault_error),
                    );
                }
            });
        });

    ctx.line_plot_states
        .entry(tile_id)
        .or_default()
        .hovered_trace = hovered_trace;
}

fn show_add_trace_button(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    ctx: &mut pane::PaneContext<'_>,
) {
    let state = ctx.line_plot_states.entry(tile_id).or_default();
    let popup_id = ui.make_persistent_id(("line_plot_add_signal", tile_id));
    let add_response = ui.button("+ Add");

    egui::Popup::from_toggle_button_response(&add_response)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(PICKER_WIDTH);
            ui.set_max_width(PICKER_WIDTH);
            ui.set_max_height(PICKER_MAX_HEIGHT);
            let candidates =
                ui::signal_picker::collect_signals(ctx.partitions, &ctx.query_engine.superdbcs);
            if let Some(candidate) =
                state
                    .picker
                    .show(ui, ("line_plot_picker_scroll", tile_id), &candidates)
            {
                let channel = match candidate.canonical {
                    Some(canonical) => action::ChannelSpec::canonical(canonical),
                    None => action::ChannelSpec::raw(candidate.raw_name),
                };
                ctx.pending_actions.push(action::Action::AddTrace {
                    pane_id: tile_id,
                    channel,
                });
                state.picker.clear();
                egui::Popup::close_id(ui.ctx(), popup_id);
            }
        });
}

fn show_trace_chip(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    idx: usize,
    trace: &action::ChannelSpec,
    result: &daqcore::query::QueryResult,
    ctx: &mut pane::PaneContext<'_>,
) -> bool {
    let palette = ctx.theme.palette();
    let color = palette.trace_color(idx);
    let mut visible = !ctx
        .line_plot_states
        .get(&tile_id)
        .is_some_and(|state| state.hidden_traces.contains(&trace.signal));

    let label = signal_ref_label(&trace.signal);
    let playhead = ctx.timeline.playhead_utc_ms;
    let active_part = ctx
        .partitions
        .iter()
        .find(|part| part.start_utc_ms <= playhead && playhead <= part.end_utc_ms);
    let unit = active_part
        .and_then(|part| ctx.query_engine.superdbcs.get(&part.superdbc_hash))
        .and_then(|db| axes::lookup_unit_in_db(db, &trace.signal))
        .unwrap_or("");
    let chip_text = match active_part
        .and(result.series.as_ref())
        .and_then(|series| sample_at_utc_ms(series, playhead))
    {
        Some(val) if unit.is_empty() => format!("{label} {val:.2}"),
        Some(val) => format!("{label} {val:.2} {unit}"),
        None => label.to_owned(),
    };

    let border_color = if visible {
        color.gamma_multiply(PILL_BORDER_ALPHA)
    } else {
        palette.grid_line
    };
    let swatch_color = if visible {
        color
    } else {
        color.gamma_multiply(HIDDEN_SWATCH_ALPHA)
    };
    let text_color = if visible {
        palette.axis_text
    } else {
        palette.muted_text
    };

    let pill = egui::Frame::NONE
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(5, 1))
        .fill(palette.faint_bg)
        .stroke(egui::Stroke::new(1.0_f32, border_color))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                paint_trace_swatch(ui, swatch_color, trace.dashed);
                ui.label(
                    egui::RichText::new(chip_text)
                        .monospace()
                        .small()
                        .color(text_color),
                );

                let (eye_rect, eye_resp) =
                    ui.allocate_exact_size(EYE_BUTTON_SIZE, egui::Sense::click());
                paint_eye(ui, eye_rect, visible, text_color);
                let eye_resp =
                    eye_resp.on_hover_text(if visible { "Hide trace" } else { "Show trace" });
                if eye_resp.clicked() {
                    let hidden = &mut ctx
                        .line_plot_states
                        .entry(tile_id)
                        .or_default()
                        .hidden_traces;
                    if visible {
                        hidden.insert(trace.signal.clone());
                    } else {
                        hidden.remove(&trace.signal);
                    }
                    visible = !visible;
                }

                if ui
                    .add(egui::Button::new("×").frame(false).small())
                    .on_hover_text("Remove trace")
                    .clicked()
                {
                    ctx.pending_actions.push(action::Action::RemoveTrace {
                        pane_id: tile_id,
                        channel_idx: idx,
                    });
                }
            });
        });

    visible && ui.rect_contains_pointer(pill.response.rect)
}

fn focus_alpha(hovered: Option<usize>, trace_idx: usize) -> f32 {
    if hovered.is_some_and(|focused| focused != trace_idx) {
        DIMMED_TRACE_ALPHA
    } else {
        1.0
    }
}

fn paint_eye(ui: &egui::Ui, rect: egui::Rect, visible: bool, color: egui::Color32) {
    let center = rect.center();
    let points = [
        (-5.5_f32, 0.0),
        (-3.2, -2.3),
        (0.0, -3.2),
        (3.2, -2.3),
        (5.5, 0.0),
        (3.2, 2.3),
        (0.0, 3.2),
        (-3.2, 2.3),
        (-5.5, 0.0),
    ]
    .map(|(x, y)| center + egui::vec2(x, y))
    .to_vec();
    ui.painter()
        .add(egui::Shape::line(points, egui::Stroke::new(1.0_f32, color)));
    if visible {
        ui.painter().circle_filled(center, 1.3, color);
    } else {
        ui.painter().line_segment(
            [
                center + egui::vec2(-5.5, 3.5),
                center + egui::vec2(5.5, -3.5),
            ],
            egui::Stroke::new(1.1_f32, color),
        );
    }
}

fn paint_trace_swatch(ui: &mut egui::Ui, color: egui::Color32, dashed: bool) {
    let (rect, _) = ui.allocate_exact_size(SWATCH_SIZE, egui::Sense::hover());
    let y = rect.center().y;
    let stroke = egui::Stroke::new(2.0_f32, color);
    if dashed {
        let mid = rect.center().x;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(mid - 1.5, y)],
            stroke,
        );
        ui.painter().line_segment(
            [egui::pos2(mid + 1.5, y), egui::pos2(rect.right(), y)],
            stroke,
        );
    } else {
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            stroke,
        );
    }
}

fn draw_series(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    series: &daqcore::series::SignalSeries,
    domain: AxisDomain,
    transform: axes::UnitAxisTransform,
    label: &str,
    color: egui::Color32,
    style: egui_plot::LineStyle,
) {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => {
            let points: Vec<[f64; 2]> = samples
                .iter()
                .map(|sample| {
                    [
                        domain.project_ms(sample.utc_ms),
                        transform.phys_to_plot(sample.value),
                    ]
                })
                .collect();
            plot_ui.line(
                egui_plot::Line::new(label, points)
                    .color(color)
                    .width(TRACE_WIDTH)
                    .style(style),
            );
        }
        daqcore::series::SignalSeries::Envelope(buckets) => {
            draw_envelope_series(plot_ui, buckets, domain, transform, label, color, style);
        }
        daqcore::series::SignalSeries::Discrete(_) => {}
    }
}

fn draw_envelope_series(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    buckets: &[daqcore::series::EnvelopeBucket],
    domain: AxisDomain,
    transform: axes::UnitAxisTransform,
    label: &str,
    color: egui::Color32,
    style: egui_plot::LineStyle,
) {
    let fill = color.gamma_multiply(ENVELOPE_FILL_ALPHA);
    let is_finite = |bucket: &daqcore::series::EnvelopeBucket| {
        bucket.min.is_finite() && bucket.max.is_finite() && bucket.mean.is_finite()
    };

    for run in buckets.split(|bucket| !is_finite(bucket)) {
        if run.is_empty() {
            continue;
        }
        // egui_plot::Polygon renders via Shape::convex_polygon, so emit one convex
        // trapezoid per adjacent pair rather than a single concave envelope polygon.
        for pair in run.windows(2) {
            let left = pair[0];
            let right = pair[1];
            if (left.max - left.min).abs() < 1e-12 && (right.max - right.min).abs() < 1e-12 {
                continue;
            }
            let lx = domain.project_ms(left.bucket_utc_ms);
            let rx = domain.project_ms(right.bucket_utc_ms);
            plot_ui.polygon(
                egui_plot::Polygon::new(
                    "",
                    vec![
                        [lx, transform.phys_to_plot(left.max)],
                        [rx, transform.phys_to_plot(right.max)],
                        [rx, transform.phys_to_plot(right.min)],
                        [lx, transform.phys_to_plot(left.min)],
                    ],
                )
                .fill_color(fill)
                .stroke(egui::Stroke::NONE)
                .allow_hover(false),
            );
        }

        let mean_points: Vec<[f64; 2]> = run
            .iter()
            .map(|bucket| {
                [
                    domain.project_ms(bucket.bucket_utc_ms),
                    transform.phys_to_plot(bucket.mean),
                ]
            })
            .collect();
        plot_ui.line(
            egui_plot::Line::new(label, mean_points)
                .color(color)
                .width(TRACE_WIDTH)
                .style(style),
        );
    }
}

fn sample_at_utc_ms(series: &daqcore::series::SignalSeries, utc_ms: i64) -> Option<f64> {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => {
            nearest_value(samples, utc_ms, |s| (s.utc_ms, s.value))
        }
        daqcore::series::SignalSeries::Envelope(buckets) => {
            nearest_value(buckets, utc_ms, |b| (b.bucket_utc_ms, b.mean))
        }
        daqcore::series::SignalSeries::Discrete(_) => None,
    }
}

fn nearest_value<T>(
    items: &[T],
    target_ms: i64,
    extract: impl Fn(&T) -> (i64, f64),
) -> Option<f64> {
    let idx = items.partition_point(|item| extract(item).0 <= target_ms);
    let within_gap = |&(ts, val): &(i64, f64)| {
        val.is_finite() && target_ms.abs_diff(ts) <= PLAYHEAD_READOUT_MAX_GAP_MS
    };
    let left = idx
        .checked_sub(1)
        .map(|i| extract(&items[i]))
        .filter(within_gap);
    let right = items.get(idx).map(&extract).filter(within_gap);

    match (left, right) {
        (Some((lt, lv)), Some((rt, rv))) => {
            Some(if target_ms.abs_diff(lt) <= target_ms.abs_diff(rt) {
                lv
            } else {
                rv
            })
        }
        (Some((_, val)), None) | (None, Some((_, val))) => Some(val),
        (None, None) => None,
    }
}

fn format_x_tick(domain: AxisDomain, value: f64, step_size: f64) -> String {
    match domain {
        AxisDomain::TimeUtcMs { origin_utc_ms } => {
            if origin_utc_ms >= EPOCH_MS_ONE_DAY {
                let utc_ms = domain.unproject_x(value);
                if let Some(dt) = chrono::DateTime::from_timestamp_millis(utc_ms) {
                    return if step_size < 1.0 {
                        dt.format("%H:%M:%S%.3f").to_string()
                    } else {
                        dt.format("%H:%M:%S").to_string()
                    };
                }
            }
            let decimals = if step_size >= 1.0 {
                0
            } else if step_size >= 0.1 {
                1
            } else if step_size >= 0.01 {
                2
            } else {
                3
            };
            format!("{value:.decimals$}s")
        }
    }
}

fn signal_ref_label(signal: &daqcore::query::SignalRef) -> &str {
    match signal {
        daqcore::query::SignalRef::Raw(name) | daqcore::query::SignalRef::Canonical(name) => {
            name.as_str()
        }
    }
}

#[cfg(test)]
mod tests;
