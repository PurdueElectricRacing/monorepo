use crate::{action, pane, ui};

const ENVELOPE_FILL_ALPHA: f32 = 0.18;
const TRACE_WIDTH: f32 = 1.6;
const PLAYHEAD_WIDTH: f32 = 1.5;
const MIN_PLOT_BINS: usize = 128;
const EPOCH_MS_ONE_DAY: i64 = 86_400_000;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EnvelopePoint {
    pub x: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

#[derive(Default, Debug)]
pub struct YtPlotState;

pub fn is_setpoint_channel(channel: &action::ChannelSpec) -> bool {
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
    let _state = ctx.yt_plot_states.entry(tile_id).or_default();
    let palette = ctx.theme.palette();
    let blocked = ui::overlay::blocks_canvas_input(ui.ctx());

    let queried: Vec<_> = traces
        .iter()
        .map(|trace| ctx.query_signal(&trace.signal, daqcore::query::LodSelection::Auto))
        .collect();

    let origin_utc_ms = ctx.timeline.start_utc_ms;
    let domain = AxisDomain::TimeUtcMs { origin_utc_ms };
    let span_ms = ctx
        .timeline
        .end_utc_ms
        .saturating_sub(ctx.timeline.start_utc_ms);
    let span_s = (span_ms.max(1) as f64) / 1_000.0;
    let max_bins = ((ui.available_width().max(64.0) * 2.0) as usize).max(MIN_PLOT_BINS);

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
                draw_series(plot_ui, series, domain, label, color, style, max_bins);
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

fn draw_series(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    series: &daqcore::series::SignalSeries,
    domain: AxisDomain,
    label: &str,
    color: egui::Color32,
    style: egui_plot::LineStyle,
    max_bins: usize,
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
            let runs = coalesce_envelope_runs(buckets, domain, max_bins);
            for run in runs {
                // egui_plot::Polygon renders via Shape::convex_polygon, so emit one convex
                // trapezoid per adjacent pair rather than a single concave envelope polygon.
                for pair in run.windows(2) {
                    let left = pair[0];
                    let right = pair[1];
                    if (left.max - left.min).abs() < 1e-12 && (right.max - right.min).abs() < 1e-12
                    {
                        continue;
                    }
                    plot_ui.polygon(
                        egui_plot::Polygon::new(
                            "",
                            vec![
                                [left.x, left.max],
                                [right.x, right.max],
                                [right.x, right.min],
                                [left.x, left.min],
                            ],
                        )
                        .fill_color(fill)
                        .stroke(egui::Stroke::NONE)
                        .allow_hover(false),
                    );
                }

                let mean_points: Vec<[f64; 2]> = run.iter().map(|pt| [pt.x, pt.mean]).collect();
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

pub(crate) fn coalesce_envelope_runs(
    buckets: &[daqcore::series::EnvelopeBucket],
    domain: AxisDomain,
    max_bins: usize,
) -> Vec<Vec<EnvelopePoint>> {
    let max_bins = max_bins.max(1);
    let mut runs = Vec::new();
    let mut current: Vec<&daqcore::series::EnvelopeBucket> = Vec::new();

    for bucket in buckets {
        if bucket.min.is_finite() && bucket.max.is_finite() && bucket.mean.is_finite() {
            current.push(bucket);
        } else if !current.is_empty() {
            runs.push(coalesce_contiguous_run(&current, domain, max_bins));
            current.clear();
        }
    }
    if !current.is_empty() {
        runs.push(coalesce_contiguous_run(&current, domain, max_bins));
    }
    runs
}

fn coalesce_contiguous_run(
    run: &[&daqcore::series::EnvelopeBucket],
    domain: AxisDomain,
    max_bins: usize,
) -> Vec<EnvelopePoint> {
    if run.len() <= max_bins {
        return run
            .iter()
            .map(|bucket| EnvelopePoint {
                x: domain.project_ms(bucket.bucket_utc_ms),
                min: bucket.min,
                max: bucket.max,
                mean: bucket.mean,
            })
            .collect();
    }

    let mut out = Vec::with_capacity(max_bins);
    for bin_idx in 0..max_bins {
        let start = bin_idx * run.len() / max_bins;
        let end = ((bin_idx + 1) * run.len() / max_bins).max(start + 1);
        let slice = &run[start..end.min(run.len())];
        if slice.is_empty() {
            continue;
        }
        let mut min_val = f64::INFINITY;
        let mut max_val = f64::NEG_INFINITY;
        let mut mean_sum = 0.0;
        for bucket in slice {
            min_val = min_val.min(bucket.min);
            max_val = max_val.max(bucket.max);
            mean_sum += bucket.mean;
        }
        let x0 = domain.project_ms(slice[0].bucket_utc_ms);
        let x1 = domain.project_ms(slice[slice.len() - 1].bucket_utc_ms);
        out.push(EnvelopePoint {
            x: 0.5 * (x0 + x1),
            min: min_val,
            max: max_val,
            mean: mean_sum / slice.len() as f64,
        });
    }
    out
}

pub(crate) fn format_x_tick(domain: AxisDomain, value: f64, step_size: f64) -> String {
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

pub(crate) fn signal_ref_label(signal: &daqcore::query::SignalRef) -> &str {
    match signal {
        daqcore::query::SignalRef::Raw(name) | daqcore::query::SignalRef::Canonical(name) => {
            name.as_str()
        }
    }
}
