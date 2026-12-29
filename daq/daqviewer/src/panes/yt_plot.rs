use crate::{action, pane, ui};
use std::{collections::HashMap, fmt};

const ENVELOPE_FILL_ALPHA: f32 = 0.18;
const TRACE_WIDTH: f32 = 1.6;
const PLAYHEAD_WIDTH: f32 = 1.5;
const EPOCH_MS_ONE_DAY: i64 = 86_400_000;
const PICKER_WIDTH: f32 = 260.0;
const PICKER_MAX_HEIGHT: f32 = 260.0;
const SWATCH_SIZE: egui::Vec2 = egui::vec2(14.0, 10.0);

/// X-axis coordinate projection seam so future lap-distance overlays do not rewrite YtPlot.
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
pub struct YtPlotState {
    picker: ui::signal_picker::SignalPicker,
}

impl fmt::Debug for YtPlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("YtPlotState").finish_non_exhaustive()
    }
}

fn is_setpoint_channel(channel: &action::ChannelSpec) -> bool {
    if channel.dashed {
        return true;
    }
    let name = signal_ref_label(&channel.signal);
    let signal_part = name.rsplit('.').next().unwrap_or(name);
    signal_part.split('_').any(|token| {
        token.eq_ignore_ascii_case("setpoint")
            || token.eq_ignore_ascii_case("request")
            || token.eq_ignore_ascii_case("req")
            || token.eq_ignore_ascii_case("cmd")
            || token.eq_ignore_ascii_case("target")
            || token.eq_ignore_ascii_case("sp")
    })
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();

    let queried: Vec<_> = traces
        .iter()
        .map(|trace| ctx.query_signal(&trace.signal, daqcore::query::LodSelection::Auto))
        .collect();
    let loading = queried.iter().any(|res| !res.missing_tiles.is_empty());

    show_trace_header(ui, tile_id, traces, &queried, loading, ctx);
    ui.separator();

    let blocked = ui::overlay::blocks_canvas_input(ui.ctx());
    let origin_utc_ms = ctx.timeline.start_utc_ms;
    let domain = AxisDomain::TimeUtcMs { origin_utc_ms };
    let span_ms = ctx
        .timeline
        .end_utc_ms
        .saturating_sub(ctx.timeline.start_utc_ms);
    let span_s = (span_ms.max(1) as f64) / 1_000.0;

    let x_axis = egui_plot::AxisHints::new_x()
        .formatter(move |mark, _| format_x_tick(domain, mark.value, mark.step_size));

    egui_plot::Plot::new(("yt_plot", tile_id))
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .show_axes([true, true])
        .show_grid([true, true])
        .show_x(!blocked)
        .show_y(!blocked)
        .custom_x_axes(vec![x_axis])
        .show(ui, |plot_ui| {
            plot_ui.set_plot_bounds_x(0.0..=span_s);

            for (idx, (trace, result)) in traces.iter().zip(&queried).enumerate() {
                let Some(series) = &result.series else {
                    continue;
                };
                let color = palette.trace_color(idx);
                let style = if is_setpoint_channel(trace) {
                    egui_plot::LineStyle::dashed_dense()
                } else {
                    egui_plot::LineStyle::Solid
                };
                let label = signal_ref_label(&trace.signal);
                draw_series(plot_ui, series, domain, label, color, style);
            }

            if span_ms > 0 {
                let playhead_x = domain.project_ms(ctx.timeline.playhead_utc_ms);
                plot_ui.vline(
                    egui_plot::VLine::new("playhead", playhead_x)
                        .color(palette.playhead)
                        .width(PLAYHEAD_WIDTH)
                        .allow_hover(false),
                );
            }
        });
}

fn show_trace_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    queried: &[daqcore::query::QueryResult],
    loading: bool,
    ctx: &mut pane::PaneContext<'_>,
) {
    let palette = ctx.theme.palette();
    let state = ctx.yt_plot_states.entry(tile_id).or_default();
    let popup_id = ui.make_persistent_id(("yt_plot_add_signal", tile_id));

    egui::ScrollArea::horizontal()
        .id_salt(("yt_plot_header", tile_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let add_response = ui.button("+ Add");
                egui::Popup::from_toggle_button_response(&add_response)
                    .id(popup_id)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_min_width(PICKER_WIDTH);
                        ui.set_max_width(PICKER_WIDTH);
                        ui.set_max_height(PICKER_MAX_HEIGHT);
                        let candidates = ui::signal_picker::collect_signals(
                            ctx.partitions,
                            &ctx.query_engine.superdbcs,
                        );
                        if let Some(candidate) =
                            state
                                .picker
                                .show(ui, ("yt_plot_picker_scroll", tile_id), &candidates)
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

                for (idx, (trace, result)) in traces.iter().zip(queried).enumerate() {
                    let color = palette.trace_color(idx);
                    let dashed = is_setpoint_channel(trace);
                    paint_trace_swatch(ui, color, dashed);

                    let label = signal_ref_label(&trace.signal);
                    let unit =
                        resolve_unit(&trace.signal, ctx.partitions, &ctx.query_engine.superdbcs);
                    let chip_text =
                        match result.series.as_ref().and_then(|series| {
                            sample_at_utc_ms(series, ctx.timeline.playhead_utc_ms)
                        }) {
                            Some(val) if unit.is_empty() => format!("{label} {val:.2}"),
                            Some(val) => format!("{label} {val:.2} {unit}"),
                            None => label.to_owned(),
                        };
                    ui.label(egui::RichText::new(chip_text).monospace().small());

                    if ui.small_button("×").on_hover_text("Remove trace").clicked() {
                        ctx.pending_actions.push(action::Action::RemoveTrace {
                            pane_id: tile_id,
                            channel_idx: idx,
                        });
                    }
                }

                if loading {
                    ui.label(egui::RichText::new("Loading...").italics().small().weak());
                }
            });
        });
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
    label: &str,
    color: egui::Color32,
    style: egui_plot::LineStyle,
) {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => {
            let points: Vec<[f64; 2]> = samples
                .iter()
                .map(|sample| [domain.project_ms(sample.utc_ms), sample.value])
                .collect();
            plot_ui.line(
                egui_plot::Line::new(label, points)
                    .color(color)
                    .width(TRACE_WIDTH)
                    .style(style),
            );
        }
        daqcore::series::SignalSeries::Envelope(buckets) => {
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
                    if (left.max - left.min).abs() < 1e-12 && (right.max - right.min).abs() < 1e-12
                    {
                        continue;
                    }
                    let lx = domain.project_ms(left.bucket_utc_ms);
                    let rx = domain.project_ms(right.bucket_utc_ms);
                    plot_ui.polygon(
                        egui_plot::Polygon::new(
                            "",
                            vec![
                                [lx, left.max],
                                [rx, right.max],
                                [rx, right.min],
                                [lx, left.min],
                            ],
                        )
                        .fill_color(fill)
                        .stroke(egui::Stroke::NONE)
                        .allow_hover(false),
                    );
                }

                let mean_points: Vec<[f64; 2]> = run
                    .iter()
                    .map(|bucket| [domain.project_ms(bucket.bucket_utc_ms), bucket.mean])
                    .collect();
                plot_ui.line(
                    egui_plot::Line::new(label, mean_points)
                        .color(color)
                        .width(TRACE_WIDTH)
                        .style(style),
                );
            }
        }
        daqcore::series::SignalSeries::Discrete(_) => {}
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
    let left = idx
        .checked_sub(1)
        .map(|i| extract(&items[i]))
        .filter(|(_, val)| val.is_finite());
    let right = items
        .get(idx)
        .map(&extract)
        .filter(|(_, val)| val.is_finite());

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

fn resolve_unit<'a>(
    signal: &daqcore::query::SignalRef,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> &'a str {
    for part in partitions {
        if let Some(db) = superdbcs.get(&part.superdbc_hash)
            && let Some(unit) = lookup_unit_in_db(db, signal)
        {
            return unit;
        }
    }
    for db in superdbcs.values() {
        if let Some(unit) = lookup_unit_in_db(db, signal) {
            return unit;
        }
    }
    ""
}

fn lookup_unit_in_db<'a>(
    db: &'a daqcore::superdbc::database::Database,
    signal: &daqcore::query::SignalRef,
) -> Option<&'a str> {
    match signal {
        daqcore::query::SignalRef::Raw(raw) => db.signal_by_raw_name(raw).map(|sig| sig.unit()),
        daqcore::query::SignalRef::Canonical(canonical) => {
            db.signal_by_canonical(canonical).map(|sig| sig.unit())
        }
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
