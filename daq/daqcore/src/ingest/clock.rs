//! 3-tier clock correlation mapping MCU `ticks_ms` to Unix UTC milliseconds.

use crate::{ingest, superdbc};
use chrono::{Datelike as _, TimeZone as _};

/// Nominal DAQ MCU tick rate (1 tick = 1 ms), used for single-point and non-physical slope fallbacks.
const UNIT_SLOPE: f64 = 1.0;
/// Maximum allowed deviation from unit slope before assuming GPS regression is non-physical.
const MAX_PHYSICAL_SLOPE_DEVIATION: f64 = 0.1;
/// Coarse RTC-anchored window used to reject u-blox cold-start dates before satellite lock.
const RTC_GPS_COARSE_WINDOW_MS: f64 = 86_400_000.0;
/// Unit-slope intercept tolerance for median-consensus outlier rejection.
const MEDIAN_INTERCEPT_TOLERANCE_MS: f64 = 10_000.0;
/// Residual threshold for second-pass OLS trimming when the median residual is tight.
const REFINED_RESIDUAL_TOLERANCE_MS: f64 = 2_000.0;
const REFINED_MEDIAN_CEILING_MS: f64 = 1_000.0;
/// Minimum UTC separation inserted between overlapping Tier-3 mtime-estimated boot epochs.
const TIER3_OVERLAP_GAP_MS: i64 = 1_000;

/// Provenance tier establishing how a boot epoch's `ticks_ms` map onto UTC wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ClockConfidence {
    /// Linear regression fitted to decoded `gps_time` CAN frames.
    GpsSynced,
    /// Anchored to STM32 hardware RTC timestamps embedded in rotated `.log` filenames.
    RtcEstimated,
    /// Fallback anchored to a valid host file modification time.
    FileMtimeEstimated,
}

/// Affine mapping `utc_ms = round(clock_slope * ticks_ms + clock_intercept_ms)` for a boot epoch.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClockCorrelation {
    pub clock_slope: f64,
    pub clock_intercept_ms: f64,
    pub clock_rms_ms: f64,
    pub confidence: ClockConfidence,
    pub anchor_count: usize,
}

impl ClockCorrelation {
    pub fn ticks_to_utc_ms(&self, ticks_ms: u32) -> i64 {
        (self.clock_slope * f64::from(ticks_ms) + self.clock_intercept_ms).round() as i64
    }

    pub fn ticks_to_datetime(&self, ticks_ms: u32) -> Option<chrono::DateTime<chrono::Utc>> {
        let unix_ms = self.ticks_to_utc_ms(ticks_ms);
        chrono::DateTime::from_timestamp_millis(unix_ms)
    }
}

/// Validated `(ticks_ms, utc_ms)` pair extracted from a decoded `gps_time` CAN message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpsTimeSample {
    pub ticks_ms: u32,
    pub utc_ms: i64,
}

/// 3-tier robust clock correlator for stitched `.log` boot epochs.
pub struct ClockCorrelator;

impl ClockCorrelator {
    /// Correlate a sequence of stitched boot epochs in order, shifting overlapping Tier-3
    /// mtime-estimated epochs forward so their timeline windows remain disjoint.
    pub fn correlate_epochs(
        epochs: &[ingest::BootEpoch],
        files: &[ingest::SourceFileMeta],
        database: &superdbc::database::Database,
    ) -> Vec<Option<ClockCorrelation>> {
        let mut results = Vec::with_capacity(epochs.len());
        let mut prev_tier3_end_utc_ms: Option<i64> = None;

        for epoch in epochs {
            let mut correlation = Self::correlate_epoch(epoch, files, database);

            if let Some(corr) = correlation.as_mut()
                && corr.confidence == ClockConfidence::FileMtimeEstimated
                && let (Some(first), Some(last)) = (epoch.frames.first(), epoch.frames.last())
            {
                let start_utc = corr.ticks_to_utc_ms(first.frame.ticks_ms);
                if let Some(prev_end) = prev_tier3_end_utc_ms
                    && start_utc <= prev_end
                {
                    let adjusted_start = prev_end + TIER3_OVERLAP_GAP_MS;
                    corr.clock_intercept_ms =
                        (adjusted_start as f64) - f64::from(first.frame.ticks_ms);
                }
                prev_tier3_end_utc_ms = Some(corr.ticks_to_utc_ms(last.frame.ticks_ms));
            }

            results.push(correlation);
        }

        results
    }

    /// Correlate a single stitched boot epoch across GPS, RTC filename, and file mtime tiers.
    ///
    /// Returns `None` when none of the three tiers provide a valid anchor within
    /// `MIN_VALID_LOG_YEAR..=MAX_VALID_LOG_YEAR`.
    pub fn correlate_epoch(
        epoch: &ingest::BootEpoch,
        files: &[ingest::SourceFileMeta],
        database: &superdbc::database::Database,
    ) -> Option<ClockCorrelation> {
        let first_ticks_ms = epoch.frames.first()?.frame.ticks_ms;

        let mut gps_samples = Vec::new();
        for item in &epoch.frames {
            let Some(bus) = database.bus_by_id(item.frame.bus_id()) else {
                continue;
            };
            let Ok(decoded) = bus.decode(item.frame.can_identity(), &item.frame.payload) else {
                continue;
            };
            if decoded.name() != "gps_time" {
                continue;
            }
            if let Some(utc_ms) = decode_gps_time_utc_ms(&decoded) {
                gps_samples.push(GpsTimeSample {
                    ticks_ms: item.frame.ticks_ms,
                    utc_ms,
                });
            }
        }

        let mut rtc_intercepts = Vec::new();
        for &file_idx in &epoch.source_file_indices {
            let Some(rtc_utc_ms) = files.get(file_idx).and_then(|meta| meta.rtc_timestamp_ms)
            else {
                continue;
            };
            let Some(ticks_ms) = epoch
                .frames
                .iter()
                .find(|f| f.source_file_idx == file_idx)
                .map(|f| f.frame.ticks_ms)
            else {
                continue;
            };
            rtc_intercepts.push((rtc_utc_ms as f64) - f64::from(ticks_ms));
        }

        let rtc_median = (!rtc_intercepts.is_empty()).then(|| median(&rtc_intercepts));
        if let Some(gps_corr) = correlate_gps_tier(&gps_samples, rtc_median) {
            return Some(gps_corr);
        }

        if let Some(rtc_corr) = correlate_rtc_tier(&rtc_intercepts) {
            return Some(rtc_corr);
        }

        let valid_mtime_ms = epoch
            .frames
            .first()
            .and_then(|f| files.get(f.source_file_idx))
            .and_then(|meta| meta.mtime_unix_ms)
            .filter(|&ms| is_valid_log_utc_ms(ms))
            .or_else(|| {
                epoch.source_file_indices.iter().find_map(|&idx| {
                    files
                        .get(idx)?
                        .mtime_unix_ms
                        .filter(|&ms| is_valid_log_utc_ms(ms))
                })
            })?;

        Some(ClockCorrelation {
            clock_slope: UNIT_SLOPE,
            clock_intercept_ms: (valid_mtime_ms as f64) - f64::from(first_ticks_ms),
            clock_rms_ms: 0.0,
            confidence: ClockConfidence::FileMtimeEstimated,
            anchor_count: 1,
        })
    }

    /// Fit a `GpsSynced` correlation directly from pre-extracted GPS samples.
    pub fn correlate_gps(gps_samples: &[GpsTimeSample]) -> Option<ClockCorrelation> {
        correlate_gps_tier(gps_samples, None)
    }
}

/// Decode a `gps_time` SuperDBC message into Unix UTC milliseconds if its calendar fields are valid.
pub fn decode_gps_time_utc_ms(decoded: &superdbc::decode::DecodedMessage) -> Option<i64> {
    let signal_u64 = |name: &str| -> Option<u64> {
        let val = decoded.signal(name)?.physical().round();
        if val.is_finite() && val >= 0.0 {
            Some(val as u64)
        } else {
            None
        }
    };

    let year = signal_u64("year")?;
    let month = signal_u64("month")?;
    let day = signal_u64("day")?;
    let hour = signal_u64("hour")?;
    let minute = signal_u64("minute")?;
    let second = signal_u64("second")?;
    let millisecond = signal_u64("millisecond")?;

    let full_year = i32::try_from(if year < 100 { 2000 + year } else { year }).ok()?;
    if !(ingest::MIN_VALID_LOG_YEAR..=ingest::MAX_VALID_LOG_YEAR).contains(&full_year) {
        return None;
    }

    let naive = chrono::NaiveDate::from_ymd_opt(
        full_year,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    )?
    .and_hms_milli_opt(
        u32::try_from(hour).ok()?,
        u32::try_from(minute).ok()?,
        u32::try_from(second).ok()?,
        u32::try_from(millisecond).ok()?,
    )?;
    Some(chrono::Utc.from_utc_datetime(&naive).timestamp_millis())
}

#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

fn correlate_gps_tier(
    gps_samples: &[GpsTimeSample],
    rtc_median_intercept: Option<f64>,
) -> Option<ClockCorrelation> {
    if gps_samples.is_empty() {
        return None;
    }

    let mut points: Vec<Point> = gps_samples
        .iter()
        .map(|s| Point {
            x: f64::from(s.ticks_ms),
            y: s.utc_ms as f64,
        })
        .collect();

    // Discard u-blox cold-start dates before satellite lock when an RTC filename anchors the day.
    if let Some(rtc_intercept) = rtc_median_intercept {
        let within_day: Vec<Point> = points
            .iter()
            .copied()
            .filter(|p| ((p.y - p.x) - rtc_intercept).abs() <= RTC_GPS_COARSE_WINDOW_MS)
            .collect();
        if !within_day.is_empty() {
            points = within_day;
        }
    }

    if points.len() >= 3 {
        let intercepts: Vec<f64> = points.iter().map(|p| p.y - p.x).collect();
        let median_b = median(&intercepts);
        let inliers: Vec<Point> = points
            .iter()
            .copied()
            .filter(|p| ((p.y - p.x) - median_b).abs() <= MEDIAN_INTERCEPT_TOLERANCE_MS)
            .collect();
        if !inliers.is_empty() {
            points = inliers;
        }
    }

    let (mut slope, mut intercept) = linear_regression(&points)?;

    // Second-pass residual trim removes smaller single-frame GPS glitches when most points agree.
    if points.len() >= 4 {
        let abs_residuals: Vec<f64> = points
            .iter()
            .map(|p| (p.y - (slope * p.x + intercept)).abs())
            .collect();
        if median(&abs_residuals) <= REFINED_MEDIAN_CEILING_MS {
            let refined: Vec<Point> = points
                .iter()
                .zip(abs_residuals.iter())
                .filter(|(_, res)| **res <= REFINED_RESIDUAL_TOLERANCE_MS)
                .map(|(p, _)| *p)
                .collect();
            if refined.len() >= 2 && refined.len() < points.len() {
                points = refined;
                (slope, intercept) = linear_regression(&points)?;
            }
        }
    }

    if !slope.is_finite() || (slope - UNIT_SLOPE).abs() > MAX_PHYSICAL_SLOPE_DEVIATION {
        log::warn!(
            "GPS regression slope ({:.9}) is non-physical; falling back to unit slope",
            slope
        );
        slope = UNIT_SLOPE;
        intercept = points.iter().map(|p| p.y - slope * p.x).sum::<f64>() / (points.len() as f64);
    }

    Some(ClockCorrelation {
        clock_slope: slope,
        clock_intercept_ms: intercept,
        clock_rms_ms: rms_error(&points, slope, intercept),
        confidence: ClockConfidence::GpsSynced,
        anchor_count: points.len(),
    })
}

fn correlate_rtc_tier(intercepts: &[f64]) -> Option<ClockCorrelation> {
    if intercepts.is_empty() {
        return None;
    }

    let inliers;
    let active = if intercepts.len() >= 3 {
        let median_b = median(intercepts);
        inliers = intercepts
            .iter()
            .copied()
            .filter(|b| (b - median_b).abs() <= MEDIAN_INTERCEPT_TOLERANCE_MS)
            .collect::<Vec<_>>();
        if inliers.is_empty() {
            intercepts
        } else {
            &inliers
        }
    } else {
        intercepts
    };

    let mean_intercept = active.iter().sum::<f64>() / (active.len() as f64);
    let mse = active
        .iter()
        .map(|b| {
            let err = b - mean_intercept;
            err * err
        })
        .sum::<f64>()
        / (active.len() as f64);

    Some(ClockCorrelation {
        clock_slope: UNIT_SLOPE,
        clock_intercept_ms: mean_intercept,
        clock_rms_ms: mse.sqrt(),
        confidence: ClockConfidence::RtcEstimated,
        anchor_count: active.len(),
    })
}

fn is_valid_log_utc_ms(utc_ms: i64) -> bool {
    chrono::DateTime::from_timestamp_millis(utc_ms).is_some_and(|dt| {
        (ingest::MIN_VALID_LOG_YEAR..=ingest::MAX_VALID_LOG_YEAR).contains(&dt.year())
    })
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        0.5 * (sorted[mid - 1] + sorted[mid])
    } else {
        sorted[mid]
    }
}

fn rms_error(points: &[Point], slope: f64, intercept: f64) -> f64 {
    let mse = points
        .iter()
        .map(|p| {
            let err = p.y - (slope * p.x + intercept);
            err * err
        })
        .sum::<f64>()
        / (points.len() as f64);
    mse.sqrt()
}

/// Centered ordinary least squares fit for `y = slope * x + intercept`.
///
/// Centering avoids catastrophic cancellation when `y` is a large Unix epoch millisecond value.
fn linear_regression(points: &[Point]) -> Option<(f64, f64)> {
    if points.is_empty() {
        return None;
    }
    if points.len() == 1 {
        let p = points[0];
        return Some((UNIT_SLOPE, p.y - UNIT_SLOPE * p.x));
    }

    let n = points.len() as f64;
    let mean_x = points.iter().map(|p| p.x).sum::<f64>() / n;
    let mean_y = points.iter().map(|p| p.y).sum::<f64>() / n;

    let mut sum_dx_dy = 0.0;
    let mut sum_dx2 = 0.0;
    for p in points {
        let dx = p.x - mean_x;
        let dy = p.y - mean_y;
        sum_dx_dy += dx * dy;
        sum_dx2 += dx * dx;
    }

    if sum_dx2.abs() < 1e-9 {
        return Some((UNIT_SLOPE, mean_y - UNIT_SLOPE * mean_x));
    }

    let slope = sum_dx_dy / sum_dx2;
    let intercept = mean_y - slope * mean_x;
    Some((slope, intercept))
}
