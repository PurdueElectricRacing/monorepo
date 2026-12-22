use crate::{ingest, superdbc};
use chrono::TimeZone as _;

/// Nominal DAQ MCU tick rate (1 tick = 1 ms) used when slope fitting is unavailable or non-physical.
const UNIT_SLOPE: f64 = 1.0;
/// Minimum inlier GPS tick span required before fitting crystal drift instead of unit slope.
const MIN_SLOPE_FIT_SPAN_MS: f64 = 30_000.0;
/// Maximum allowed deviation from unit slope before assuming GPS regression is non-physical.
const MAX_PHYSICAL_SLOPE_DEVIATION: f64 = 0.005;
/// Unit-slope intercept radius for consensus outlier rejection.
const CONSENSUS_INTERCEPT_TOLERANCE_MS: f64 = 10_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ClockConfidence {
    /// Linear regression fitted to decoded `gps_time` CAN frames.
    GpsSynced,
    /// Explicitly anchored from a human-supplied start timestamp.
    Manual,
}

impl ClockConfidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GpsSynced => "GpsSynced",
            Self::Manual => "Manual",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "GpsSynced" => Some(Self::GpsSynced),
            "Manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClockCorrelation {
    pub clock_slope: f64,
    pub clock_intercept_ms: f64,
    pub clock_rms_ms: f64,
    pub confidence: ClockConfidence,
    pub anchor_count: usize,
}

impl ClockCorrelation {
    pub fn manual(first_ticks_ms: u32, start_utc_ms: i64) -> Self {
        Self {
            clock_slope: UNIT_SLOPE,
            clock_intercept_ms: (start_utc_ms as f64) - f64::from(first_ticks_ms),
            clock_rms_ms: 0.0,
            confidence: ClockConfidence::Manual,
            anchor_count: 1,
        }
    }

    pub fn ticks_to_utc_ms(&self, ticks_ms: u32) -> i64 {
        (self.clock_slope * f64::from(ticks_ms) + self.clock_intercept_ms).round() as i64
    }

    pub fn ticks_to_datetime(&self, ticks_ms: u32) -> Option<chrono::DateTime<chrono::Utc>> {
        let unix_ms = self.ticks_to_utc_ms(ticks_ms);
        chrono::DateTime::from_timestamp_millis(unix_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpsTimeSample {
    pub ticks_ms: u32,
    pub utc_ms: i64,
}

pub struct ClockCorrelator;

impl ClockCorrelator {
    /// Epochs without valid GPS frames yield `None` so callers can request a manual anchor.
    pub fn correlate_epochs(
        epochs: &[ingest::BootEpoch],
        database: &superdbc::database::Database,
    ) -> Vec<Option<ClockCorrelation>> {
        epochs
            .iter()
            .map(|epoch| Self::correlate_epoch(epoch, database))
            .collect()
    }

    pub fn correlate_epoch(
        epoch: &ingest::BootEpoch,
        database: &superdbc::database::Database,
    ) -> Option<ClockCorrelation> {
        let mut gps_samples = Vec::new();
        for item in &epoch.frames {
            let Some(message) = database.message(item.frame.bus_id(), item.frame.can_identity())
            else {
                continue;
            };
            if message.name() != "gps_time" {
                continue;
            }
            let Ok(decoded) = message.decode(&item.frame.payload) else {
                continue;
            };
            if let Some(utc_ms) = decode_gps_time_utc_ms(&decoded) {
                gps_samples.push(GpsTimeSample {
                    ticks_ms: item.frame.ticks_ms,
                    utc_ms,
                });
            }
        }

        Self::correlate_gps(&gps_samples)
    }

    pub fn correlate_gps(gps_samples: &[GpsTimeSample]) -> Option<ClockCorrelation> {
        let raw_points: Vec<Point> = gps_samples
            .iter()
            .map(|s| Point {
                x: f64::from(s.ticks_ms),
                y: s.utc_ms as f64,
            })
            .collect();

        let points = select_consensus_inliers(&raw_points)?;
        let (slope, intercept) = fit_clock_line(&points);

        Some(ClockCorrelation {
            clock_slope: slope,
            clock_intercept_ms: intercept,
            clock_rms_ms: rms_error(&points, slope, intercept),
            confidence: ClockConfidence::GpsSynced,
            anchor_count: points.len(),
        })
    }
}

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

/// Pick the densest unit-slope intercept cluster (breaking ties toward later samples, after GPS lock)
/// and require at least half of all samples to agree.
fn select_consensus_inliers(points: &[Point]) -> Option<Vec<Point>> {
    if points.is_empty() {
        return None;
    }
    if points.len() == 1 {
        return Some(points.to_vec());
    }

    let mut indexed: Vec<(f64, usize)> = points
        .iter()
        .enumerate()
        .map(|(idx, p)| (p.y - p.x, idx))
        .collect();
    indexed.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut left = 0;
    let mut right = 0;
    let mut best_key = (0usize, 0usize);
    let mut best_intercept = indexed[0].0;

    for &(anchor_b, orig_idx) in &indexed {
        while anchor_b - indexed[left].0 > CONSENSUS_INTERCEPT_TOLERANCE_MS {
            left += 1;
        }
        while right < indexed.len()
            && indexed[right].0 - anchor_b <= CONSENSUS_INTERCEPT_TOLERANCE_MS
        {
            right += 1;
        }
        let candidate_key = (right - left, orig_idx);
        if candidate_key > best_key {
            best_key = candidate_key;
            best_intercept = anchor_b;
        }
    }

    let inliers: Vec<Point> = points
        .iter()
        .copied()
        .filter(|p| ((p.y - p.x) - best_intercept).abs() <= CONSENSUS_INTERCEPT_TOLERANCE_MS)
        .collect();

    (inliers.len() >= points.len().div_ceil(2)).then_some(inliers)
}

fn unit_slope_intercept(points: &[Point]) -> f64 {
    points.iter().map(|p| p.y - UNIT_SLOPE * p.x).sum::<f64>() / (points.len() as f64)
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

/// Fit centered OLS when the GPS tick span is wide enough to observe crystal drift; otherwise
/// anchor with unit slope so short-window sampling jitter cannot extrapolate large skew.
fn fit_clock_line(points: &[Point]) -> (f64, f64) {
    let min_x = points.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let max_x = points.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    if max_x - min_x < MIN_SLOPE_FIT_SPAN_MS {
        return (UNIT_SLOPE, unit_slope_intercept(points));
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

    let slope = sum_dx_dy / sum_dx2;
    if !slope.is_finite() || (slope - UNIT_SLOPE).abs() > MAX_PHYSICAL_SLOPE_DEVIATION {
        log::warn!(
            "GPS regression slope ({:.9}) is non-physical; falling back to unit slope",
            slope
        );
        return (UNIT_SLOPE, unit_slope_intercept(points));
    }

    (slope, mean_y - slope * mean_x)
}
