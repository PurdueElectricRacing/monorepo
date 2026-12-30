use std::ops;

const DEFAULT_STALENESS_MS: i64 = 250;
const MAX_SCATTER_POINTS: usize = 4_000;
const COMET_TRAIL_MS: i64 = 2_500;
const MAX_INFERRED_STALENESS_MS: i64 = 5_000;
const GRADIENT_BINS: usize = 16;
const BOUNDS_PAD_FRACTION: f64 = 0.06;
const FLAT_PAD_FRACTION: f64 = 0.05;
const G_RING_MIN_EXTENT: f64 = 1.65;
const POINT_GRADIENT_ALPHA: f32 = 0.82;

pub struct ScatterPoint {
    pub utc_ms: i64,
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
}

#[derive(Default)]
pub struct ColorBins {
    pub bins: Vec<(egui::Color32, Vec<[f64; 2]>)>,
    pub z_range: Option<(f64, f64)>,
}

pub struct CometSlice {
    pub play_idx: usize,
    pub trail_range: ops::RangeInclusive<usize>,
}

pub fn align_scatter(
    x_series: &daqcore::series::SignalSeries,
    y_series: &daqcore::series::SignalSeries,
    z_series: Option<&daqcore::series::SignalSeries>,
) -> Vec<ScatterPoint> {
    let x_pts = extract_raw_points(x_series);
    let y_pts = extract_raw_points(y_series);
    if x_pts.is_empty() || y_pts.is_empty() {
        return Vec::new();
    }

    let grid = union_timestamps(&x_pts, &y_pts);
    let x_resampled = resample_linear(&x_pts, &grid, infer_staleness_ms(&x_pts));
    let y_resampled = resample_linear(&y_pts, &grid, infer_staleness_ms(&y_pts));

    let mut points: Vec<ScatterPoint> = grid
        .into_iter()
        .zip(x_resampled)
        .zip(y_resampled)
        .filter_map(|((utc_ms, x), y)| {
            Some(ScatterPoint {
                utc_ms,
                x: x?,
                y: y?,
                z: None,
            })
        })
        .collect();

    if let Some(z_ser) = z_series {
        let z_pts = extract_raw_points(z_ser);
        if !z_pts.is_empty() && !points.is_empty() {
            let aligned_ts: Vec<i64> = points.iter().map(|p| p.utc_ms).collect();
            let z_resampled = resample_linear(&z_pts, &aligned_ts, infer_staleness_ms(&z_pts));
            for (pt, z) in points.iter_mut().zip(z_resampled) {
                pt.z = z;
            }
        }
    }

    if points.len() > MAX_SCATTER_POINTS {
        let step = points.len().div_ceil(MAX_SCATTER_POINTS).max(1);
        points = points.into_iter().step_by(step).collect();
    }

    points
}

pub fn compute_axis_bounds(vals: impl Iterator<Item = f64>) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for v in vals {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return (-1.0, 1.0);
    }
    let span = (hi - lo).abs();
    let pad = if span < 1e-6 {
        (lo.abs() * FLAT_PAD_FRACTION).max(1.0)
    } else {
        span * BOUNDS_PAD_FRACTION
    };
    (lo - pad, hi + pad)
}

pub fn resolve_plot_bounds(
    x_bounds: (f64, f64),
    y_bounds: (f64, f64),
    equal_aspect: bool,
    show_g_rings: bool,
    plot_size: egui::Vec2,
) -> ((f64, f64), (f64, f64)) {
    let (mut x_min, mut x_max) = x_bounds;
    let (mut y_min, mut y_max) = y_bounds;

    if show_g_rings {
        x_min = x_min.min(-G_RING_MIN_EXTENT);
        x_max = x_max.max(G_RING_MIN_EXTENT);
        y_min = y_min.min(-G_RING_MIN_EXTENT);
        y_max = y_max.max(G_RING_MIN_EXTENT);
    }

    if equal_aspect {
        let x_span = (x_max - x_min).abs().max(1e-6);
        let y_span = (y_max - y_min).abs().max(1e-6);
        let aspect = f64::from(plot_size.x.max(1.0)) / f64::from(plot_size.y.max(1.0));
        if x_span / y_span < aspect {
            let target_x_span = y_span * aspect;
            let x_mid = 0.5 * (x_min + x_max);
            x_min = x_mid - 0.5 * target_x_span;
            x_max = x_mid + 0.5 * target_x_span;
        } else {
            let target_y_span = x_span / aspect;
            let y_mid = 0.5 * (y_min + y_max);
            y_min = y_mid - 0.5 * target_y_span;
            y_max = y_mid + 0.5 * target_y_span;
        }
    }

    ((x_min, x_max), (y_min, y_max))
}

/// Smooth Blue -> Cyan -> Green -> Yellow -> Red gradient for normalized values in 0..=1.
pub fn scalar_to_color(t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let (r, g, b) = if t < 0.25 {
        let u = t / 0.25;
        (40.0 * (1.0 - u), 110.0 + 130.0 * u, 245.0)
    } else if t < 0.5 {
        let u = (t - 0.25) / 0.25;
        (40.0 * u, 240.0, 245.0 * (1.0 - u) + 80.0 * u)
    } else if t < 0.75 {
        let u = (t - 0.5) / 0.25;
        (40.0 + 215.0 * u, 240.0 - 25.0 * u, 80.0 * (1.0 - u))
    } else {
        let u = (t - 0.75) / 0.25;
        (255.0, 215.0 * (1.0 - u) + 55.0 * u, 50.0 * u)
    };
    egui::Color32::from_rgb(r as u8, g as u8, b as u8)
}

pub fn bin_color_points(points: &[ScatterPoint], default_color: egui::Color32) -> ColorBins {
    if points.is_empty() {
        return ColorBins::default();
    }

    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    for pt in points {
        if let Some(z) = pt.z {
            z_min = z_min.min(z);
            z_max = z_max.max(z);
        }
    }

    if z_min.is_finite() && z_max.is_finite() {
        let z_span = (z_max - z_min).abs().max(1e-9);
        let mut raw_bins: Vec<Vec<[f64; 2]>> = vec![Vec::new(); GRADIENT_BINS];
        for pt in points {
            let Some(z) = pt.z else {
                continue;
            };
            let norm = ((z - z_min) / z_span).clamp(0.0, 1.0);
            let bin = ((norm * (GRADIENT_BINS - 1) as f64).round() as usize).min(GRADIENT_BINS - 1);
            raw_bins[bin].push([pt.x, pt.y]);
        }

        let bins = raw_bins
            .into_iter()
            .enumerate()
            .filter(|(_, pts)| !pts.is_empty())
            .map(|(bin_idx, pts)| {
                let t = bin_idx as f32 / (GRADIENT_BINS - 1) as f32;
                (scalar_to_color(t).gamma_multiply(POINT_GRADIENT_ALPHA), pts)
            })
            .collect();

        return ColorBins {
            bins,
            z_range: Some((z_min, z_max)),
        };
    }

    let all_pts = points.iter().map(|pt| [pt.x, pt.y]).collect();
    ColorBins {
        bins: vec![(default_color, all_pts)],
        z_range: None,
    }
}

pub fn comet_slice(points: &[ScatterPoint], playhead_utc_ms: i64) -> Option<CometSlice> {
    if points.is_empty() {
        return None;
    }
    let hi = points.partition_point(|pt| pt.utc_ms <= playhead_utc_ms);
    let play_idx = hi.saturating_sub(1).min(points.len() - 1);
    let trail_start = points[play_idx].utc_ms.saturating_sub(COMET_TRAIL_MS);
    let lo = points
        .partition_point(|pt| pt.utc_ms < trail_start)
        .min(play_idx);
    Some(CometSlice {
        play_idx,
        trail_range: lo..=play_idx,
    })
}

fn extract_raw_points(series: &daqcore::series::SignalSeries) -> Vec<(i64, f64)> {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => samples
            .iter()
            .filter(|s| s.value.is_finite())
            .map(|s| (s.utc_ms, s.value))
            .collect(),
        _ => Vec::new(),
    }
}

fn union_timestamps(a: &[(i64, f64)], b: &[(i64, f64)]) -> Vec<i64> {
    let mut grid = Vec::with_capacity(a.len() + b.len());
    grid.extend(a.iter().map(|&(t, _)| t));
    grid.extend(b.iter().map(|&(t, _)| t));
    grid.sort_unstable();
    grid.dedup();
    grid
}

/// Scale staleness tolerance up for low-rate signals (e.g. 1 Hz thermals vs 50 Hz IMU)
/// while still rejecting long dropouts.
fn infer_staleness_ms(points: &[(i64, f64)]) -> i64 {
    let mut deltas: Vec<i64> = points
        .windows(2)
        .map(|pair| pair[1].0.saturating_sub(pair[0].0))
        .filter(|&dt| dt > 0)
        .collect();
    if deltas.is_empty() {
        return DEFAULT_STALENESS_MS;
    }
    deltas.sort_unstable();
    let median_dt = deltas[(deltas.len() - 1) / 2];
    DEFAULT_STALENESS_MS.max(median_dt.saturating_mul(3).min(MAX_INFERRED_STALENESS_MS))
}

fn resample_linear(points: &[(i64, f64)], grid: &[i64], staleness_ms: i64) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(grid.len());
    if points.is_empty() {
        out.resize(grid.len(), None);
        return out;
    }

    let mut cursor = 0usize;
    for &target_ms in grid {
        while cursor + 1 < points.len() && points[cursor + 1].0 <= target_ms {
            cursor += 1;
        }
        let (t0, v0) = points[cursor];
        if t0 == target_ms {
            out.push(Some(v0));
            continue;
        }
        if target_ms < t0 {
            out.push(None);
            continue;
        }
        let Some(&(t1, v1)) = points.get(cursor + 1) else {
            out.push(None);
            continue;
        };
        let dt = t1.saturating_sub(t0);
        if dt <= 0 || dt > staleness_ms {
            out.push(None);
            continue;
        }
        let alpha = (target_ms - t0) as f64 / dt as f64;
        out.push(Some(v0 + alpha * (v1 - v0)));
    }
    out
}
