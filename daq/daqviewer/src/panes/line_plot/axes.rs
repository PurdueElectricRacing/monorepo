use crate::{action, model};
use std::collections::{HashMap, HashSet};

const MIN_AXIS_THICKNESS: f32 = 14.0;
const BOUNDS_PAD_FRACTION: f64 = 0.05;
const MIN_SPAN: f64 = 1e-9;

/// Affine mapping between a unit group's physical Y values and the primary plot Y space.
#[derive(Clone, Copy, Debug)]
pub struct UnitAxisTransform {
    scale: f64,
    offset: f64,
}

impl UnitAxisTransform {
    const IDENTITY: Self = Self {
        scale: 1.0,
        offset: 0.0,
    };

    fn from_ranges(primary_min: f64, primary_max: f64, sec_min: f64, sec_max: f64) -> Self {
        let p_span = (primary_max - primary_min).abs();
        let s_span = (sec_max - sec_min).abs();
        if p_span < MIN_SPAN || s_span < MIN_SPAN || !p_span.is_finite() || !s_span.is_finite() {
            return Self::IDENTITY;
        }
        let scale = p_span / s_span;
        let offset = primary_min - sec_min * scale;
        Self { scale, offset }
    }

    pub fn phys_to_plot(self, y_phys: f64) -> f64 {
        self.offset + self.scale * y_phys
    }

    fn plot_to_phys(self, y_plot: f64) -> f64 {
        (y_plot - self.offset) / self.scale
    }
}

struct UnitGroup {
    unit: String,
    transform: UnitAxisTransform,
}

pub struct YAxisLayout {
    pub primary_bounds: (f64, f64),
    groups: Vec<UnitGroup>,
    trace_groups: Vec<Option<usize>>,
}

impl YAxisLayout {
    pub fn build(
        traces: &[action::ChannelSpec],
        queried: &[daqcore::query::QueryResult],
        hidden: &HashSet<daqcore::query::SignalRef>,
        timeline: &model::TimelineViewport,
        partitions: &[daqcore::query::PartitionDescriptor],
        superdbcs: &HashMap<String, daqcore::superdbc::database::Database>,
    ) -> Self {
        let mut units: Vec<Option<String>> = Vec::new();
        let mut bounds: Vec<(f64, f64)> = Vec::new();
        let mut trace_groups = Vec::with_capacity(traces.len());

        for (trace, result) in traces.iter().zip(queried) {
            if hidden.contains(&trace.signal) {
                trace_groups.push(None);
                continue;
            }
            let unit = resolve_trace_unit(&trace.signal, timeline, partitions, superdbcs);
            let group_idx = match unit.and_then(|u| {
                units
                    .iter()
                    .position(|existing| existing.as_deref() == Some(u))
            }) {
                Some(idx) => idx,
                None => {
                    units.push(unit.map(str::to_owned));
                    bounds.push((f64::INFINITY, f64::NEG_INFINITY));
                    units.len() - 1
                }
            };
            trace_groups.push(Some(group_idx));

            if let Some(series) = &result.series {
                extend_series_bounds(&mut bounds[group_idx], series);
            }
        }

        let primary_idx = bounds
            .iter()
            .position(|(lo, hi)| lo.is_finite() && hi.is_finite())
            .unwrap_or(0);
        for bound in &mut bounds {
            *bound = normalize_bounds(bound.0, bound.1);
        }
        let primary_bounds = bounds.get(primary_idx).copied().unwrap_or((-1.0, 1.0));
        let (primary_min, primary_max) = primary_bounds;

        let groups = units
            .into_iter()
            .zip(bounds)
            .enumerate()
            .map(|(idx, (unit, (lo, hi)))| {
                let transform = if idx == primary_idx {
                    UnitAxisTransform::IDENTITY
                } else {
                    UnitAxisTransform::from_ranges(primary_min, primary_max, lo, hi)
                };
                UnitGroup {
                    unit: unit.unwrap_or_default(),
                    transform,
                }
            })
            .collect();

        Self {
            primary_bounds,
            groups,
            trace_groups,
        }
    }

    pub fn is_multi_unit(&self) -> bool {
        self.groups.len() > 1
    }

    pub fn transform_for_trace(&self, trace_idx: usize) -> UnitAxisTransform {
        self.trace_groups
            .get(trace_idx)
            .copied()
            .flatten()
            .and_then(|group_idx| self.groups.get(group_idx))
            .map_or(UnitAxisTransform::IDENTITY, |group| group.transform)
    }

    pub fn axis_hints(&self, compact_y: bool) -> Vec<egui_plot::AxisHints<'static>> {
        if self.groups.is_empty() {
            return vec![
                egui_plot::AxisHints::new_y()
                    .placement(egui_plot::HPlacement::Left)
                    .min_thickness(MIN_AXIS_THICKNESS),
            ];
        }

        self.groups
            .iter()
            .enumerate()
            .map(|(idx, group)| {
                let placement = if idx % 2 == 1 {
                    egui_plot::HPlacement::Right
                } else {
                    egui_plot::HPlacement::Left
                };
                let mut hint = egui_plot::AxisHints::new_y()
                    .placement(placement)
                    .min_thickness(MIN_AXIS_THICKNESS);
                if compact_y {
                    hint = hint.label_spacing(16.0..=26.0);
                } else if !group.unit.is_empty() {
                    hint = hint.label_spacing(28.0..=40.0);
                }

                let tf = group.transform;
                let unit = group.unit.clone();
                hint.formatter(move |mark, _| {
                    format_y_tick(tf, mark.value, mark.step_size, &unit, compact_y)
                })
            })
            .collect()
    }
}

pub fn lookup_unit_in_db<'a>(
    db: &'a daqcore::superdbc::database::Database,
    signal: &daqcore::query::SignalRef,
) -> Option<&'a str> {
    match signal {
        daqcore::query::SignalRef::Raw(raw) => {
            db.signal_by_raw_name(raw).map(|sig| sig.unit().trim())
        }
        daqcore::query::SignalRef::Canonical(canonical) => db
            .signal_by_canonical(canonical)
            .map(|sig| sig.unit().trim()),
    }
}

pub fn resolve_trace_unit<'a>(
    signal: &daqcore::query::SignalRef,
    timeline: &model::TimelineViewport,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a str> {
    let playhead = timeline.playhead_utc_ms;
    if let Some(unit) = partitions
        .iter()
        .find(|part| part.start_utc_ms <= playhead && playhead <= part.end_utc_ms)
        .and_then(|part| superdbcs.get(&part.superdbc_hash))
        .and_then(|db| lookup_unit_in_db(db, signal))
    {
        return Some(unit);
    }

    let has_window = timeline.end_utc_ms > timeline.start_utc_ms;
    for part in partitions {
        if has_window
            && (part.end_utc_ms < timeline.start_utc_ms || part.start_utc_ms > timeline.end_utc_ms)
        {
            continue;
        }
        if let Some(db) = superdbcs.get(&part.superdbc_hash)
            && let Some(unit) = lookup_unit_in_db(db, signal)
        {
            return Some(unit);
        }
    }
    None
}

fn extend_series_bounds(bounds: &mut (f64, f64), series: &daqcore::series::SignalSeries) {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => {
            for sample in samples {
                if sample.value.is_finite() {
                    bounds.0 = bounds.0.min(sample.value);
                    bounds.1 = bounds.1.max(sample.value);
                }
            }
        }
        daqcore::series::SignalSeries::Envelope(buckets) => {
            for bucket in buckets {
                if !bucket.min.is_finite() || !bucket.max.is_finite() || !bucket.mean.is_finite() {
                    continue;
                }
                bounds.0 = bounds.0.min(bucket.min);
                bounds.1 = bounds.1.max(bucket.max);
            }
        }
        daqcore::series::SignalSeries::Discrete(_) => {}
    }
}

fn normalize_bounds(lo: f64, hi: f64) -> (f64, f64) {
    if !lo.is_finite() || !hi.is_finite() {
        return (-1.0, 1.0);
    }
    if (hi - lo).abs() < 1e-6 {
        let pad = (lo.abs() * BOUNDS_PAD_FRACTION).max(1.0);
        return (lo - pad, hi + pad);
    }
    let pad = (hi - lo) * BOUNDS_PAD_FRACTION;
    (lo - pad, hi + pad)
}

fn format_y_tick(
    tf: UnitAxisTransform,
    plot_value: f64,
    plot_step: f64,
    unit: &str,
    compact_y: bool,
) -> String {
    let raw = tf.plot_to_phys(plot_value);
    let step = (plot_step / tf.scale.abs().max(MIN_SPAN)).max(1e-6);
    let decimals = (-step.log10().floor() as isize).clamp(0, 3) as usize;
    let zero_threshold = 0.5 * 10_f64.powi(-(decimals as i32));
    let value = if raw.abs() < zero_threshold { 0.0 } else { raw };
    let number = egui::emath::format_with_decimals_in_range(value, decimals..=decimals);

    if unit.is_empty() {
        number
    } else if compact_y {
        format!("{number} {unit}")
    } else {
        format!("{number}\n{unit}")
    }
}
