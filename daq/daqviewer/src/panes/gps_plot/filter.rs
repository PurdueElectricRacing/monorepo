use crate::panes;
use std::{f64, mem};

pub const DEFAULT_MAX_DISTANCE_M: u32 = 500;
pub const MIN_MAX_DISTANCE_M: u32 = 50;
pub const MAX_MAX_DISTANCE_M: u32 = 50_000;

pub const DEFAULT_FULL_RES_THRESHOLD_SECS: u32 = 300;
pub const DEFAULT_OVERVIEW_10HZ_THRESHOLD_SECS: u32 = 1_800;
pub const MIN_LOD_THRESHOLD_SECS: u32 = 10;
pub const MAX_LOD_THRESHOLD_SECS: u32 = 7_200;

const EARTH_RADIUS_METERS: f64 = 6_371_008.8;
const MIN_NONZERO_DEG: f64 = 1e-4;
const MAX_OVERVIEW_BUCKET_SPAN_DEG: f64 = 0.01;
const MAX_GPS_STEP_SPEED_MPS: f64 = 80.0;
const MAX_CONTIGUOUS_GAP_MS: i64 = 2_500;
const MAX_CONTIGUOUS_STEP_METERS: f64 = 50.0;
const MIN_GPS_STALENESS_MS: i64 = 1_000;
const MAX_TRAIL_POINTS: usize = 2_048;

const PAST_ALPHA: f32 = 0.92;
const FUTURE_ALPHA: f32 = 0.30;
const PAST_WIDTH: f32 = 2.4;
const FUTURE_WIDTH: f32 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct TrackPoint {
    pub utc_ms: i64,
    pub lat: f64,
    pub lon: f64,
    pub east_m: f64,
    pub north_m: f64,
    pub color_val: Option<f64>,
    pub norm_color: Option<f32>,
    pub gap_before: bool,
}

#[derive(Default)]
pub struct GpsTrack {
    pub points: Vec<TrackPoint>,
    pub color_range: Option<(f64, f64)>,
}

pub struct StyledPolyline {
    pub color: egui::Color32,
    pub width: f32,
    pub points: Vec<[f64; 2]>,
}

/// Choose GPS query resolution from the viewport time span alone, since a 2D map's
/// pixel width does not correspond to time.
pub fn lod_for_span(
    span_ms: i64,
    full_res_threshold_secs: u32,
    overview_10hz_threshold_secs: u32,
) -> daqcore::series::LodTier {
    let span_ms = span_ms.max(0);
    let full_ms = i64::from(full_res_threshold_secs) * 1_000;
    let ten_hz_ms = i64::from(overview_10hz_threshold_secs.max(full_res_threshold_secs)) * 1_000;
    if span_ms <= full_ms {
        daqcore::series::LodTier::FullRes
    } else if span_ms <= ten_hz_ms {
        daqcore::series::LodTier::Overview10Hz
    } else {
        daqcore::series::LodTier::Overview1Hz
    }
}

pub fn build_track(
    lat_series: &daqcore::series::SignalSeries,
    lon_series: &daqcore::series::SignalSeries,
    color_series: Option<&daqcore::series::SignalSeries>,
    max_distance_m: u32,
) -> GpsTrack {
    let clean_lat = sanitize_coordinate_series(lat_series, 90.0);
    let clean_lon = sanitize_coordinate_series(lon_series, 180.0);
    if clean_lat.is_empty() || clean_lon.is_empty() {
        return GpsTrack::default();
    }

    let mut grid = Vec::with_capacity(clean_lat.len() + clean_lon.len());
    grid.extend(clean_lat.iter().map(|&(t, _)| t));
    grid.extend(clean_lon.iter().map(|&(t, _)| t));
    grid.sort_unstable();
    grid.dedup();

    let lat_staleness = panes::resample::infer_staleness_ms(&clean_lat).max(MIN_GPS_STALENESS_MS);
    let lon_staleness = panes::resample::infer_staleness_ms(&clean_lon).max(MIN_GPS_STALENESS_MS);
    let lat_resampled = panes::resample::resample_linear(&clean_lat, &grid, lat_staleness);
    let lon_resampled = panes::resample::resample_linear(&clean_lon, &grid, lon_staleness);

    let candidates: Vec<(i64, f64, f64)> = grid
        .into_iter()
        .zip(lat_resampled)
        .zip(lon_resampled)
        .filter_map(|((utc_ms, lat), lon)| {
            let (lat, lon) = (lat?, lon?);
            if lat.is_finite()
                && lon.is_finite()
                && lat.abs() > MIN_NONZERO_DEG
                && lon.abs() > MIN_NONZERO_DEG
                && lat.abs() <= 90.0
                && lon.abs() <= 180.0
            {
                Some((utc_ms, lat, lon))
            } else {
                None
            }
        })
        .collect();

    if candidates.is_empty() {
        return GpsTrack::default();
    }

    let Some(origin_lat) = median_f64(candidates.iter().map(|&(_, lat, _)| lat).collect()) else {
        return GpsTrack::default();
    };
    let Some(origin_lon) = median_f64(candidates.iter().map(|&(_, _, lon)| lon).collect()) else {
        return GpsTrack::default();
    };

    let lat_scale = (f64::consts::PI / 180.0) * EARTH_RADIUS_METERS;
    let lon_scale = lat_scale * origin_lat.to_radians().cos();
    let max_dist = f64::from(max_distance_m);

    let mut filtered: Vec<(i64, f64, f64, f64, f64)> = Vec::with_capacity(candidates.len());
    for (utc_ms, lat, lon) in candidates {
        let east_m = (lon - origin_lon) * lon_scale;
        let north_m = (lat - origin_lat) * lat_scale;
        if east_m.hypot(north_m) > max_dist {
            continue;
        }

        if let Some(&(prev_t, _, _, prev_e, prev_n)) = filtered.last() {
            let dt_ms = utc_ms.saturating_sub(prev_t);
            if dt_ms > 0 && dt_ms <= MAX_CONTIGUOUS_GAP_MS {
                let step_m = (east_m - prev_e).hypot(north_m - prev_n);
                let dt_s = (dt_ms as f64 / 1000.0).max(0.02);
                if step_m / dt_s > MAX_GPS_STEP_SPEED_MPS {
                    continue;
                }
            }
        }

        filtered.push((utc_ms, lat, lon, east_m, north_m));
    }

    if filtered.is_empty() {
        return GpsTrack::default();
    }

    let stride = filtered.len().div_ceil(MAX_TRAIL_POINTS).max(1);
    let mut points = Vec::with_capacity(filtered.len() / stride + 2);
    let mut prev_kept: Option<(i64, f64, f64)> = None;

    for &(utc_ms, lat, lon, east_m, north_m) in filtered.iter().step_by(stride) {
        let gap_before = prev_kept.is_some_and(|(pt, pe, pn)| {
            let dt_ms = utc_ms.saturating_sub(pt);
            let step_m = (east_m - pe).hypot(north_m - pn);
            dt_ms > MAX_CONTIGUOUS_GAP_MS * (stride as i64)
                || step_m > MAX_CONTIGUOUS_STEP_METERS * (stride as f64)
        });
        prev_kept = Some((utc_ms, east_m, north_m));
        points.push(TrackPoint {
            utc_ms,
            lat,
            lon,
            east_m,
            north_m,
            color_val: None,
            norm_color: None,
            gap_before,
        });
    }

    if let Some(&(utc_ms, lat, lon, east_m, north_m)) = filtered.last()
        && points.last().is_none_or(|pt| pt.utc_ms != utc_ms)
    {
        let gap_before = prev_kept.is_some_and(|(pt, pe, pn)| {
            let dt_ms = utc_ms.saturating_sub(pt);
            let step_m = (east_m - pe).hypot(north_m - pn);
            dt_ms > MAX_CONTIGUOUS_GAP_MS || step_m > MAX_CONTIGUOUS_STEP_METERS
        });
        points.push(TrackPoint {
            utc_ms,
            lat,
            lon,
            east_m,
            north_m,
            color_val: None,
            norm_color: None,
            gap_before,
        });
    }

    let color_range = color_series.and_then(|series| attach_color(&mut points, series));
    GpsTrack {
        points,
        color_range,
    }
}

pub fn point_at_or_before(points: &[TrackPoint], target_utc_ms: i64) -> Option<usize> {
    let hi = points.partition_point(|pt| pt.utc_ms <= target_utc_ms);
    hi.checked_sub(1)
}

pub fn build_polylines(
    points: &[TrackPoint],
    playhead_utc_ms: i64,
    default_color: egui::Color32,
) -> Vec<StyledPolyline> {
    if points.len() < 2 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut batch: Vec<[f64; 2]> = Vec::new();
    let mut active_key: Option<(u8, bool)> = None;
    let mut active_style: Option<(egui::Color32, f32)> = None;

    let flush = |out: &mut Vec<StyledPolyline>,
                 batch: &mut Vec<[f64; 2]>,
                 key: &mut Option<(u8, bool)>,
                 style: &mut Option<(egui::Color32, f32)>| {
        if batch.len() >= 2
            && let Some((color, width)) = *style
        {
            out.push(StyledPolyline {
                color,
                width,
                points: mem::take(batch),
            });
        } else {
            batch.clear();
        }
        *key = None;
        *style = None;
    };

    let bins = panes::color_scale::GRADIENT_BINS;
    for i in 1..points.len() {
        let prev = points[i - 1];
        let curr = points[i];
        if curr.gap_before {
            flush(&mut out, &mut batch, &mut active_key, &mut active_style);
            continue;
        }

        let is_past = curr.utc_ms <= playhead_utc_ms;
        let color_bin = match curr.norm_color {
            Some(v) => {
                ((v.clamp(0.0, 1.0) * (bins - 1) as f32).round() as usize).min(bins - 1) as u8
            }
            None => u8::MAX,
        };
        let key = (color_bin, is_past);

        let base_color = if color_bin == u8::MAX {
            default_color
        } else {
            panes::color_scale::scalar_to_color(f32::from(color_bin) / (bins - 1) as f32)
        };
        let alpha = if is_past { PAST_ALPHA } else { FUTURE_ALPHA };
        let width = if is_past { PAST_WIDTH } else { FUTURE_WIDTH };

        let p0 = [prev.east_m, prev.north_m];
        let p1 = [curr.east_m, curr.north_m];

        if active_key == Some(key) && batch.last() == Some(&p0) {
            batch.push(p1);
        } else {
            flush(&mut out, &mut batch, &mut active_key, &mut active_style);
            batch.push(p0);
            batch.push(p1);
            active_key = Some(key);
            active_style = Some((base_color.gamma_multiply(alpha), width));
        }
    }
    flush(&mut out, &mut batch, &mut active_key, &mut active_style);
    out
}

/// Sanitize a coordinate series before interpolation so (0, 0) pre-fix points and
/// mixed-lock overview buckets never pollute adjacent valid fixes.
fn sanitize_coordinate_series(
    series: &daqcore::series::SignalSeries,
    max_abs_deg: f64,
) -> Vec<(i64, f64)> {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => samples
            .iter()
            .filter(|s| {
                s.value.is_finite()
                    && s.value.abs() > MIN_NONZERO_DEG
                    && s.value.abs() <= max_abs_deg
            })
            .map(|s| (s.utc_ms, s.value))
            .collect(),
        daqcore::series::SignalSeries::Envelope(buckets) => buckets
            .iter()
            .filter(|b| {
                b.mean.is_finite()
                    && b.min.is_finite()
                    && b.max.is_finite()
                    && b.min.abs() > MIN_NONZERO_DEG
                    && b.max.abs() > MIN_NONZERO_DEG
                    && b.mean.abs() > MIN_NONZERO_DEG
                    && b.min.abs() <= max_abs_deg
                    && b.max.abs() <= max_abs_deg
                    && (b.max - b.min).abs() <= MAX_OVERVIEW_BUCKET_SPAN_DEG
            })
            .map(|b| (b.bucket_utc_ms, b.mean))
            .collect(),
        daqcore::series::SignalSeries::Discrete(_) => Vec::new(),
    }
}

fn attach_color(
    points: &mut [TrackPoint],
    series: &daqcore::series::SignalSeries,
) -> Option<(f64, f64)> {
    let samples = extract_scalar_samples(series);
    if samples.is_empty() || points.is_empty() {
        return None;
    }

    let grid: Vec<i64> = points.iter().map(|pt| pt.utc_ms).collect();
    let staleness = panes::resample::infer_staleness_ms(&samples).max(MIN_GPS_STALENESS_MS);
    let resampled = panes::resample::resample_linear(&samples, &grid, staleness);

    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for (pt, val) in points.iter_mut().zip(resampled) {
        pt.color_val = val;
        if let Some(v) = val {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
    }

    if !(min_v.is_finite() && max_v.is_finite()) {
        return None;
    }

    let span = (max_v - min_v).abs().max(1e-9);
    for pt in points.iter_mut() {
        pt.norm_color = pt
            .color_val
            .map(|v| ((v - min_v) / span).clamp(0.0, 1.0) as f32);
    }

    Some((min_v, max_v))
}

fn extract_scalar_samples(series: &daqcore::series::SignalSeries) -> Vec<(i64, f64)> {
    match series {
        daqcore::series::SignalSeries::Raw(samples) => samples
            .iter()
            .filter(|s| s.value.is_finite())
            .map(|s| (s.utc_ms, s.value))
            .collect(),
        daqcore::series::SignalSeries::Envelope(buckets) => buckets
            .iter()
            .filter(|b| b.mean.is_finite())
            .map(|b| (b.bucket_utc_ms, b.mean))
            .collect(),
        daqcore::series::SignalSeries::Discrete(_) => Vec::new(),
    }
}

fn median_f64(mut values: Vec<f64>) -> Option<f64> {
    values.retain(|v| v.is_finite());
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        Some(values[mid])
    } else {
        Some(0.5 * (values[mid - 1] + values[mid]))
    }
}

#[cfg(test)]
mod tests {
    use crate::panes;

    fn raw_series(samples: &[(i64, f64)]) -> daqcore::series::SignalSeries {
        daqcore::series::SignalSeries::Raw(
            samples
                .iter()
                .map(|&(utc_ms, value)| daqcore::series::RawSample { utc_ms, value })
                .collect(),
        )
    }

    #[test]
    fn lod_for_span_uses_configurable_thresholds() {
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(-100, 300, 1_800),
            daqcore::series::LodTier::FullRes
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(300_000, 300, 1_800),
            daqcore::series::LodTier::FullRes
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(300_001, 300, 1_800),
            daqcore::series::LodTier::Overview10Hz
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(1_800_000, 300, 1_800),
            daqcore::series::LodTier::Overview10Hz
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(1_800_001, 300, 1_800),
            daqcore::series::LodTier::Overview1Hz
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(60_001, 60, 120),
            daqcore::series::LodTier::Overview10Hz
        );
        assert_eq!(
            panes::gps_plot::filter::lod_for_span(120_001, 60, 120),
            daqcore::series::LodTier::Overview1Hz
        );
    }

    #[test]
    fn build_track_rejects_zeros_distant_outliers_and_teleport_spikes() {
        let lat = raw_series(&[
            (1_000, 0.0),      // (0, 0) pre-fix
            (1_050, 40.43440), // single-axis zero on lon
            (1_100, 40.43440),
            (1_200, 40.43442),
            (1_300, 40.43444),
            (1_400, 41.00000), // >500m distant outlier
            (1_500, 40.43446),
            (1_550, 40.43700), // ~280m jump in 50ms (teleport spike)
            (1_600, 40.43448),
        ]);
        let lon = raw_series(&[
            (1_000, 0.0),
            (1_050, 0.0),
            (1_100, -86.91830),
            (1_200, -86.91828),
            (1_300, -86.91826),
            (1_400, -86.91830),
            (1_500, -86.91824),
            (1_550, -86.91824),
            (1_600, -86.91822),
        ]);

        let track = panes::gps_plot::filter::build_track(&lat, &lon, None, 500);
        let ts: Vec<i64> = track.points.iter().map(|pt| pt.utc_ms).collect();
        assert_eq!(ts, vec![1_100, 1_200, 1_300, 1_500, 1_600]);

        for pt in &track.points {
            assert!(pt.east_m.abs() < 10.0 && pt.north_m.abs() < 10.0);
        }
    }

    #[test]
    fn build_track_rejects_mixed_lock_overview_buckets() {
        let env_lat = daqcore::series::SignalSeries::Envelope(vec![
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 1_000,
                min: 0.0,
                max: 40.43440,
                mean: 20.21720,
            },
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 2_000,
                min: 40.43440,
                max: 40.43445,
                mean: 40.43442,
            },
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 3_000,
                min: 40.43445,
                max: 40.43450,
                mean: 40.43448,
            },
        ]);
        let env_lon = daqcore::series::SignalSeries::Envelope(vec![
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 1_000,
                min: -86.91830,
                max: 0.0,
                mean: -43.45915,
            },
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 2_000,
                min: -86.91830,
                max: -86.91825,
                mean: -86.91828,
            },
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 3_000,
                min: -86.91825,
                max: -86.91820,
                mean: -86.91822,
            },
        ]);

        let track = panes::gps_plot::filter::build_track(&env_lat, &env_lon, None, 500);
        let ts: Vec<i64> = track.points.iter().map(|pt| pt.utc_ms).collect();
        assert_eq!(ts, vec![2_000, 3_000]);
    }

    #[test]
    fn build_track_attaches_color_breaks_gaps_and_splits_polylines_at_playhead() {
        let lat = raw_series(&[
            (1_000, 40.43440),
            (1_500, 40.43445),
            (2_000, 40.43450),
            (10_000, 40.43455), // 8s gap -> gap_before = true
            (10_500, 40.43460),
        ]);
        let lon = raw_series(&[
            (1_000, -86.91830),
            (1_500, -86.91825),
            (2_000, -86.91820),
            (10_000, -86.91815),
            (10_500, -86.91810),
        ]);
        let speed = raw_series(&[(1_000, 10.0), (2_000, 20.0), (10_000, 30.0), (10_500, 30.0)]);

        let track = panes::gps_plot::filter::build_track(&lat, &lon, Some(&speed), 500);
        assert_eq!(track.color_range, Some((10.0, 30.0)));
        assert!(!track.points[1].gap_before);
        assert!(track.points[3].gap_before);
        assert_eq!(track.points[0].norm_color, Some(0.0));
        assert_eq!(track.points[4].norm_color, Some(1.0));

        assert_eq!(
            panes::gps_plot::filter::point_at_or_before(&track.points, 500),
            None
        );
        assert_eq!(
            panes::gps_plot::filter::point_at_or_before(&track.points, 1_750),
            Some(1)
        );

        let lines = panes::gps_plot::filter::build_polylines(
            &track.points,
            1_750,
            egui::Color32::from_rgb(80, 190, 255),
        );
        assert!(lines.len() >= 3);
    }
}
