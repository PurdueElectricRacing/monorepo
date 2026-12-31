use crate::panes;
use std::ops;

const MAX_SCATTER_POINTS: usize = 4_000;
const COMET_TRAIL_MS: i64 = 2_500;
const POINT_GRADIENT_ALPHA: f32 = 0.82;

pub struct ScatterPoint {
    pub utc_ms: i64,
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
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

    let mut grid = Vec::with_capacity(x_pts.len() + y_pts.len());
    grid.extend(x_pts.iter().map(|&(t, _)| t));
    grid.extend(y_pts.iter().map(|&(t, _)| t));
    grid.sort_unstable();
    grid.dedup();

    let x_resampled = panes::resample::resample_linear(
        &x_pts,
        &grid,
        panes::resample::infer_staleness_ms(&x_pts),
    );
    let y_resampled = panes::resample::resample_linear(
        &y_pts,
        &grid,
        panes::resample::infer_staleness_ms(&y_pts),
    );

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
            let z_resampled = panes::resample::resample_linear(
                &z_pts,
                &aligned_ts,
                panes::resample::infer_staleness_ms(&z_pts),
            );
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

pub type ColorBin = (egui::Color32, Vec<[f64; 2]>);

pub fn bin_color_points(
    points: &[ScatterPoint],
    default_color: egui::Color32,
) -> (Vec<ColorBin>, Option<(f64, f64)>) {
    if points.is_empty() {
        return (Vec::new(), None);
    }

    let (z_min, z_max) = points
        .iter()
        .filter_map(|pt| pt.z)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        });

    if z_min.is_finite() && z_max.is_finite() {
        let z_span = (z_max - z_min).abs().max(1e-9);
        let bins_count = panes::color_scale::GRADIENT_BINS;
        let mut raw_bins: Vec<Vec<[f64; 2]>> = vec![Vec::new(); bins_count];
        let mut no_z: Vec<[f64; 2]> = Vec::new();
        for pt in points {
            let Some(z) = pt.z else {
                no_z.push([pt.x, pt.y]);
                continue;
            };
            let norm = ((z - z_min) / z_span).clamp(0.0, 1.0);
            let bin = ((norm * (bins_count - 1) as f64).round() as usize).min(bins_count - 1);
            raw_bins[bin].push([pt.x, pt.y]);
        }

        let mut bins = Vec::with_capacity(bins_count + 1);
        if !no_z.is_empty() {
            bins.push((default_color, no_z));
        }
        for (bin_idx, pts) in raw_bins.into_iter().enumerate() {
            if pts.is_empty() {
                continue;
            }
            let t = bin_idx as f32 / (bins_count - 1) as f32;
            bins.push((
                panes::color_scale::scalar_to_color(t).gamma_multiply(POINT_GRADIENT_ALPHA),
                pts,
            ));
        }

        return (bins, Some((z_min, z_max)));
    }

    let all_pts = points.iter().map(|pt| [pt.x, pt.y]).collect();
    (vec![(default_color, all_pts)], None)
}

pub fn comet_slice(
    points: &[ScatterPoint],
    playhead_utc_ms: i64,
) -> Option<(usize, ops::RangeInclusive<usize>)> {
    let hi = points.partition_point(|pt| pt.utc_ms <= playhead_utc_ms);
    if hi == 0 {
        return None;
    }
    let play_idx = hi - 1;
    let trail_start = playhead_utc_ms.saturating_sub(COMET_TRAIL_MS);
    if points[play_idx].utc_ms < trail_start {
        return None;
    }
    let lo = points
        .partition_point(|pt| pt.utc_ms < trail_start)
        .min(play_idx);
    Some((play_idx, lo..=play_idx))
}

fn extract_raw_points(series: &daqcore::series::SignalSeries) -> Vec<(i64, f64)> {
    let daqcore::series::SignalSeries::Raw(samples) = series else {
        return Vec::new();
    };
    samples
        .iter()
        .filter(|s| s.value.is_finite())
        .map(|s| (s.utc_ms, s.value))
        .collect()
}
