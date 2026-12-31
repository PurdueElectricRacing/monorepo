use crate::panes;

const OVERVIEW_10HZ_MULTIPLIER: i64 = 6;
const EARTH_RADIUS_METERS: f64 = 6_371_008.8;
const MAX_ABS_LAT_DEG: f64 = 90.0;
const MAX_ABS_LON_DEG: f64 = 180.0;
const MIN_NONZERO_DEG: f64 = 1e-4;
const MAX_OVERVIEW_BUCKET_SPAN_DEG: f64 = 0.01;
const MAX_GPS_STEP_SPEED_MPS: f64 = 80.0;
const MAX_CONSECUTIVE_SPEED_REJECTS: usize = 3;
const MIN_STEP_DT_SECS: f64 = 0.02;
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
    pub east_m: f64,
    pub north_m: f64,
    pub color: Option<(f64, egui::Color32)>,
    pub gap_before: bool,
}

pub struct StyledPolyline {
    pub color: egui::Color32,
    pub width: f32,
    pub points: Vec<[f64; 2]>,
}

/// GPS is lower-rate than general CAN channels, so use wider, user-configurable
/// span thresholds than LodTier::for_span_ms to keep multi-minute stints smooth.
pub fn lod_for_span(span_ms: i64, full_res_ms: i64) -> daqcore::series::LodTier {
    let span_ms = span_ms.max(0);
    let ten_hz_ms = full_res_ms.saturating_mul(OVERVIEW_10HZ_MULTIPLIER);
    if span_ms <= full_res_ms {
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
    max_distance_m: f64,
) -> (Vec<TrackPoint>, Option<panes::color_scale::ColorRange>) {
    let clean_lat = sanitize_coordinate_series(lat_series, MAX_ABS_LAT_DEG);
    let clean_lon = sanitize_coordinate_series(lon_series, MAX_ABS_LON_DEG);
    let candidates: Vec<(i64, f64, f64)> =
        panes::resample::align_pair(&clean_lat, &clean_lon, MIN_GPS_STALENESS_MS)
            .into_iter()
            .filter(|&(_, lat, lon)| lat.abs() > MIN_NONZERO_DEG && lon.abs() > MIN_NONZERO_DEG)
            .collect();

    let Some(origin_lat) = median_f64(candidates.iter().map(|&(_, lat, _)| lat).collect()) else {
        return (Vec::new(), None);
    };
    let Some(origin_lon) = median_f64(candidates.iter().map(|&(_, _, lon)| lon).collect()) else {
        return (Vec::new(), None);
    };

    let lat_scale = 1.0_f64.to_radians() * EARTH_RADIUS_METERS;
    let lon_scale = lat_scale * origin_lat.to_radians().cos();

    let mut filtered: Vec<(i64, f64, f64)> = Vec::with_capacity(candidates.len());
    let mut consecutive_rejects = 0usize;
    for (utc_ms, lat, lon) in candidates {
        let east_m = (lon - origin_lon) * lon_scale;
        let north_m = (lat - origin_lat) * lat_scale;
        if east_m.hypot(north_m) > max_distance_m {
            continue;
        }

        if let Some(&(prev_t, prev_e, prev_n)) = filtered.last() {
            let dt_ms = utc_ms.saturating_sub(prev_t);
            if dt_ms > 0 && dt_ms <= MAX_CONTIGUOUS_GAP_MS {
                let step_m = (east_m - prev_e).hypot(north_m - prev_n);
                let dt_s = (dt_ms as f64 / 1000.0).max(MIN_STEP_DT_SECS);
                if step_m / dt_s > MAX_GPS_STEP_SPEED_MPS {
                    consecutive_rejects += 1;
                    if consecutive_rejects < MAX_CONSECUTIVE_SPEED_REJECTS {
                        continue;
                    }
                    // Repeated rejections mean the anchor itself was likely a glitch; drop it.
                    filtered.pop();
                }
            }
        }

        consecutive_rejects = 0;
        filtered.push((utc_ms, east_m, north_m));
    }

    if filtered.is_empty() {
        return (Vec::new(), None);
    }

    let stride = filtered.len().div_ceil(MAX_TRAIL_POINTS).max(1);
    let mut points = Vec::with_capacity(filtered.len() / stride + 2);
    let mut prev_kept: Option<(i64, f64, f64)> = None;

    for (idx, &(utc_ms, east_m, north_m)) in filtered.iter().enumerate() {
        if idx % stride != 0 && idx + 1 != filtered.len() {
            continue;
        }
        let gap_before = prev_kept.is_some_and(|(pt, pe, pn)| {
            let dt_ms = utc_ms.saturating_sub(pt);
            let step_m = (east_m - pe).hypot(north_m - pn);
            dt_ms > MAX_CONTIGUOUS_GAP_MS * (stride as i64)
                || step_m > MAX_CONTIGUOUS_STEP_METERS * (stride as f64)
        });
        prev_kept = Some((utc_ms, east_m, north_m));
        points.push(TrackPoint {
            utc_ms,
            east_m,
            north_m,
            color: None,
            gap_before,
        });
    }

    let color_range = color_series.and_then(|series| attach_color(&mut points, series));
    (points, color_range)
}

pub fn build_polylines(
    points: &[TrackPoint],
    playhead_utc_ms: i64,
    default_color: egui::Color32,
) -> Vec<StyledPolyline> {
    let mut out: Vec<StyledPolyline> = Vec::new();

    for pair in points.windows(2) {
        let [prev, curr] = [pair[0], pair[1]];
        if curr.gap_before {
            continue;
        }

        let is_past = curr.utc_ms <= playhead_utc_ms;
        let base_color = curr.color.map_or(default_color, |(_, c)| c);
        let color = base_color.gamma_multiply(if is_past { PAST_ALPHA } else { FUTURE_ALPHA });
        let width = if is_past { PAST_WIDTH } else { FUTURE_WIDTH };
        let p0 = [prev.east_m, prev.north_m];
        let p1 = [curr.east_m, curr.north_m];

        if let Some(last) = out.last_mut()
            && last.color == color
            && last.width == width
            && last.points.last() == Some(&p0)
        {
            last.points.push(p1);
        } else {
            out.push(StyledPolyline {
                color,
                width,
                points: vec![p0, p1],
            });
        }
    }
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
) -> Option<panes::color_scale::ColorRange> {
    let samples: Vec<(i64, f64)> = match series {
        daqcore::series::SignalSeries::Raw(raw) => raw
            .iter()
            .filter(|s| s.value.is_finite())
            .map(|s| (s.utc_ms, s.value))
            .collect(),
        daqcore::series::SignalSeries::Envelope(buckets) => buckets
            .iter()
            .filter(|b| b.mean.is_finite())
            .map(|b| (b.bucket_utc_ms, b.mean))
            .collect(),
        daqcore::series::SignalSeries::Discrete(_) => return None,
    };
    if samples.is_empty() || points.is_empty() {
        return None;
    }

    let grid: Vec<i64> = points.iter().map(|pt| pt.utc_ms).collect();
    let staleness = panes::resample::infer_staleness_ms(&samples).max(MIN_GPS_STALENESS_MS);
    let resampled = panes::resample::resample_linear(&samples, &grid, staleness);
    let range = panes::color_scale::ColorRange::from_values(resampled.iter().flatten().copied())?;

    for (pt, val) in points.iter_mut().zip(resampled) {
        pt.color = val.map(|v| (v, range.bin_color(v)));
    }

    Some(range)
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
