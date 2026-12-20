//! 3-tier clock correlation mapping MCU `ticks_ms` to Unix UTC milliseconds.

use crate::{ingest, superdbc};
use chrono::TimeZone as _;

/// Nominal MCU tick rate is 1 tick = 1 ms; used for single-point and non-physical slope fallbacks.
const UNIT_SLOPE: f64 = 1.0;
/// Maximum allowed deviation from unit slope before assuming GPS regression is non-physical.
const MAX_PHYSICAL_SLOPE_DEVIATION: f64 = 0.1;
/// Coarse RTC-anchored window (1 day) used to reject u-blox cold-start dates before satellite lock.
const RTC_GPS_COARSE_WINDOW_MS: f64 = 86_400_000.0;
/// Unit-slope intercept tolerance (10 s) for median-consensus outlier rejection.
const MEDIAN_INTERCEPT_TOLERANCE_MS: f64 = 10_000.0;
/// Residual threshold (2 s) for the second-pass OLS refinement when median residual is tight.
const REFINED_RESIDUAL_TOLERANCE_MS: f64 = 2_000.0;
/// Maximum median residual (1 s) required to trigger second-pass residual trimming.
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
    /// Fallback anchored to host file modification time or caller-supplied fallback timestamp.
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

/// Anchor pairing a file's RTC filename timestamp with the first MCU tick observed in that file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtcAnchor {
    pub ticks_ms: u32,
    pub rtc_utc_ms: i64,
}

/// 3-tier robust clock correlator for stitched `.log` boot epochs.
pub struct ClockCorrelator;

impl ClockCorrelator {
    /// Correlate a sequence of stitched boot epochs in order.
    ///
    /// Consecutive `FileMtimeEstimated` epochs are shifted forward by 1 second if their
    /// estimated windows would otherwise overlap on the timeline.
    pub fn correlate_epochs(
        epochs: &[ingest::BootEpoch],
        files: &[ingest::SourceFileMeta],
        database: &superdbc::database::Database,
        fallback_utc_ms: i64,
    ) -> Vec<ClockCorrelation> {
        let mut results = Vec::with_capacity(epochs.len());
        let mut prev_tier3_end_utc_ms: Option<i64> = None;

        for epoch in epochs {
            let mut correlation = Self::correlate_epoch(epoch, files, database, fallback_utc_ms);

            if correlation.confidence == ClockConfidence::FileMtimeEstimated
                && let (Some(first), Some(last)) = (epoch.frames.first(), epoch.frames.last())
            {
                let start_utc = correlation.ticks_to_utc_ms(first.frame.ticks_ms);
                if let Some(prev_end) = prev_tier3_end_utc_ms
                    && start_utc <= prev_end
                {
                    let adjusted_start = prev_end + TIER3_OVERLAP_GAP_MS;
                    correlation.clock_intercept_ms =
                        (adjusted_start as f64) - f64::from(first.frame.ticks_ms);
                }
                prev_tier3_end_utc_ms = Some(correlation.ticks_to_utc_ms(last.frame.ticks_ms));
            }

            results.push(correlation);
        }

        results
    }

    /// Correlate a single stitched boot epoch against SuperDBC `gps_time` frames, RTC filenames,
    /// and file modification timestamps.
    pub fn correlate_epoch(
        epoch: &ingest::BootEpoch,
        files: &[ingest::SourceFileMeta],
        database: &superdbc::database::Database,
        fallback_utc_ms: i64,
    ) -> ClockCorrelation {
        let first_ticks_ms = epoch
            .frames
            .first()
            .map(|f| f.frame.ticks_ms)
            .unwrap_or(0);
        let gps_samples = extract_gps_time_samples(&epoch.frames, database);
        let rtc_anchors = extract_rtc_anchors(epoch, files);
        let file_mtime_ms = epoch
            .frames
            .first()
            .and_then(|f| files.get(f.source_file_idx))
            .and_then(|meta| meta.mtime_unix_ms)
            .or_else(|| {
                epoch
                    .source_file_indices
                    .iter()
                    .find_map(|&idx| files.get(idx)?.mtime_unix_ms)
            });

        Self::correlate_from_anchors(
            first_ticks_ms,
            &gps_samples,
            &rtc_anchors,
            file_mtime_ms,
            fallback_utc_ms,
        )
    }

    /// Pure mathematical 3-tier correlation from pre-extracted GPS, RTC, and mtime anchors.
    pub fn correlate_from_anchors(
        first_ticks_ms: u32,
        gps_samples: &[GpsTimeSample],
        rtc_anchors: &[RtcAnchor],
        file_mtime_ms: Option<i64>,
        fallback_utc_ms: i64,
    ) -> ClockCorrelation {
        if let Some(gps_corr) = correlate_gps_tier(gps_samples, rtc_anchors) {
            return gps_corr;
        }

        if let Some(rtc_corr) = correlate_rtc_tier(rtc_anchors) {
            return rtc_corr;
        }

        let anchor_utc_ms = file_mtime_ms.unwrap_or(fallback_utc_ms);
        let clock_intercept_ms = (anchor_utc_ms as f64) - f64::from(first_ticks_ms);

        ClockCorrelation {
            clock_slope: UNIT_SLOPE,
            clock_intercept_ms,
            clock_rms_ms: 0.0,
            confidence: ClockConfidence::FileMtimeEstimated,
            anchor_count: usize::from(file_mtime_ms.is_some()),
        }
    }
}

/// Decode calendar-valid `gps_time` CAN frames from a slice of stitched raw frames.
pub fn extract_gps_time_samples(
    frames: &[ingest::StitchedFrame],
    database: &superdbc::database::Database,
) -> Vec<GpsTimeSample> {
    let mut samples = Vec::new();

    for item in frames {
        let bus_id = item.frame.bus_id();
        let Some(bus) = database.bus_by_id(bus_id) else {
            continue;
        };
        let Ok(decoded) = bus.decode(item.frame.can_identity(), &item.frame.payload) else {
            continue;
        };
        if decoded.name() != "gps_time" {
            continue;
        }

        let Some(utc_ms) = decode_gps_time_utc_ms(&decoded) else {
            continue;
        };

        samples.push(GpsTimeSample {
            ticks_ms: item.frame.ticks_ms,
            utc_ms,
        });
    }

    samples
}

/// Extract one `(first_ticks_ms, rtc_utc_ms)` anchor per RTC-named source file in the epoch.
pub fn extract_rtc_anchors(
    epoch: &ingest::BootEpoch,
    files: &[ingest::SourceFileMeta],
) -> Vec<RtcAnchor> {
    let mut anchors = Vec::new();
    let fallback_ticks = epoch.frames.first().map(|f| f.frame.ticks_ms);

    for &file_idx in &epoch.source_file_indices {
        let Some(rtc_utc_ms) = files.get(file_idx).and_then(|meta| meta.rtc_timestamp_ms) else {
            continue;
        };

        let ticks_ms = epoch
            .frames
            .iter()
            .find(|f| f.source_file_idx == file_idx)
            .map(|f| f.frame.ticks_ms)
            .or(fallback_ticks);

        if let Some(ticks_ms) = ticks_ms {
            anchors.push(RtcAnchor {
                ticks_ms,
                rtc_utc_ms,
            });
        }
    }

    anchors
}

fn decode_gps_time_utc_ms(decoded: &superdbc::decode::DecodedMessage) -> Option<i64> {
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

    let full_year = if year < 100 {
        2000 + year as i32
    } else {
        year as i32
    };
    if !(ingest::MIN_VALID_LOG_YEAR..=ingest::MAX_VALID_LOG_YEAR).contains(&full_year) {
        return None;
    }

    let naive = chrono::NaiveDate::from_ymd_opt(full_year, month as u32, day as u32)?
        .and_hms_milli_opt(hour as u32, minute as u32, second as u32, millisecond as u32)?;
    Some(chrono::Utc.from_utc_datetime(&naive).timestamp_millis())
}

#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

fn correlate_gps_tier(
    gps_samples: &[GpsTimeSample],
    rtc_anchors: &[RtcAnchor],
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

    // Discard u-blox cold-start dates (e.g. 2022 before satellite lock) when an RTC filename
    // establishes the approximate day for this boot epoch.
    if let Some(rtc_median_intercept) = median_rtc_intercept(rtc_anchors) {
        let within_day: Vec<Point> = points
            .iter()
            .copied()
            .filter(|p| ((p.y - p.x) - rtc_median_intercept).abs() <= RTC_GPS_COARSE_WINDOW_MS)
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

    // Second-pass residual trim removes smaller single-frame GPS glitches (2..10 s) when the
    // majority of points agree tightly on the fitted line.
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
            "GPS regression slope ({:.9}) is non-physical; falling back to unit slope 1.0",
            slope
        );
        slope = UNIT_SLOPE;
        intercept = points.iter().map(|p| p.y - slope * p.x).sum::<f64>() / (points.len() as f64);
    }

    let clock_rms_ms = rms_error(&points, slope, intercept);

    Some(ClockCorrelation {
        clock_slope: slope,
        clock_intercept_ms: intercept,
        clock_rms_ms,
        confidence: ClockConfidence::GpsSynced,
        anchor_count: points.len(),
    })
}

fn correlate_rtc_tier(rtc_anchors: &[RtcAnchor]) -> Option<ClockCorrelation> {
    if rtc_anchors.is_empty() {
        return None;
    }

    let mut intercepts: Vec<f64> = rtc_anchors
        .iter()
        .map(|a| (a.rtc_utc_ms as f64) - f64::from(a.ticks_ms))
        .collect();

    if intercepts.len() >= 3 {
        let median_b = median(&intercepts);
        let inliers: Vec<f64> = intercepts
            .iter()
            .copied()
            .filter(|b| (b - median_b).abs() <= MEDIAN_INTERCEPT_TOLERANCE_MS)
            .collect();
        if !inliers.is_empty() {
            intercepts = inliers;
        }
    }

    let mean_intercept = intercepts.iter().sum::<f64>() / (intercepts.len() as f64);
    let mse = intercepts
        .iter()
        .map(|b| {
            let err = b - mean_intercept;
            err * err
        })
        .sum::<f64>()
        / (intercepts.len() as f64);

    Some(ClockCorrelation {
        clock_slope: UNIT_SLOPE,
        clock_intercept_ms: mean_intercept,
        clock_rms_ms: mse.sqrt(),
        confidence: ClockConfidence::RtcEstimated,
        anchor_count: intercepts.len(),
    })
}

fn median_rtc_intercept(rtc_anchors: &[RtcAnchor]) -> Option<f64> {
    if rtc_anchors.is_empty() {
        return None;
    }
    let intercepts: Vec<f64> = rtc_anchors
        .iter()
        .map(|a| (a.rtc_utc_ms as f64) - f64::from(a.ticks_ms))
        .collect();
    Some(median(&intercepts))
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

#[cfg(test)]
mod tests {
    use crate::{ingest, superdbc};
    use chrono::TimeZone as _;

    fn utc_ms(year: i32, month: u32, day: u32, h: u32, m: u32, s: u32, ms: u32) -> i64 {
        let naive = chrono::NaiveDate::from_ymd_opt(year, month, day)
            .expect("valid date")
            .and_hms_milli_opt(h, m, s, ms)
            .expect("valid time");
        chrono::Utc.from_utc_datetime(&naive).timestamp_millis()
    }

    fn minimal_gps_superdbc() -> superdbc::database::Database {
        let json = r#"{
            "content_hash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "versions": {
                "schema_version": "1.2",
                "hash": "test-version"
            },
            "buses": {
                "VCAN": {
                    "bus_id": 0,
                    "baud_rate": 500000,
                    "nodes": [
                        { "name": "TORQUE_VECTOR", "is_external": false },
                        { "name": "DAQ", "is_external": true }
                    ],
                    "messages": [
                        {
                            "id": 86,
                            "is_extended_id": false,
                            "message_name": "gps_time",
                            "transmitter": "TORQUE_VECTOR",
                            "receivers": ["DAQ"],
                            "length_bytes": 8,
                            "nominal_period_ms": 1000,
                            "priority": 4,
                            "description": "gps time in UTC",
                            "signals": [
                                { "signal_name": "year", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 0, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "yr", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "month", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 8, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "mo", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "day", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 16, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "d", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "hour", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 24, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "h", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "minute", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 32, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "m", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "second", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 40, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "s", "choices": null, "display_format": "integer", "canonical": null },
                                { "signal_name": "millisecond", "description": "", "data_type": "uint16_t", "raw_type": "unsigned", "start_bit": 48, "bit_length": 16, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "ms", "choices": null, "display_format": "integer", "canonical": null }
                            ]
                        }
                    ]
                }
            }
        }"#;
        superdbc::database::Database::from_json(json).expect("valid test SuperDBC")
    }

    fn encode_gps_frame(
        ticks_ms: u32,
        yy: u8,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        ms: u16,
    ) -> ingest::RawFrame {
        let [ms_lo, ms_hi] = ms.to_le_bytes();
        ingest::RawFrame::new(
            ticks_ms,
            86,
            0,
            [yy, month, day, hour, minute, second, ms_lo, ms_hi],
        )
        .expect("valid gps_time frame")
    }

    #[test]
    fn tier1_gps_fits_clock_drift_and_rejects_cold_start_and_bitflip_outliers() {
        let base_utc = utc_ms(2027, 4, 12, 14, 0, 0, 0);
        let true_slope = 1.0002;
        let sample_at = |ticks_ms: u32| ingest::clock::GpsTimeSample {
            ticks_ms,
            utc_ms: (base_utc as f64 + true_slope * f64::from(ticks_ms)).round() as i64,
        };

        let samples = vec![
            // u-blox cold-start date before satellite lock.
            ingest::clock::GpsTimeSample {
                ticks_ms: 1_000,
                utc_ms: utc_ms(2022, 5, 1, 0, 0, 0, 0),
            },
            sample_at(10_000),
            sample_at(20_000),
            // 5-second single-frame glitch caught by second-pass residual refinement.
            ingest::clock::GpsTimeSample {
                ticks_ms: 30_000,
                utc_ms: sample_at(30_000).utc_ms + 5_000,
            },
            sample_at(40_000),
            sample_at(50_000),
            // Massive bit-flip glitch caught by median intercept filter.
            ingest::clock::GpsTimeSample {
                ticks_ms: 60_000,
                utc_ms: sample_at(60_000).utc_ms + 120_000,
            },
        ];
        let rtc_anchors = vec![ingest::clock::RtcAnchor {
            ticks_ms: 60_000,
            rtc_utc_ms: base_utc + 60_000,
        }];

        let corr = ingest::clock::ClockCorrelator::correlate_from_anchors(
            1_000,
            &samples,
            &rtc_anchors,
            None,
            0,
        );

        assert_eq!(corr.confidence, ingest::clock::ClockConfidence::GpsSynced);
        assert_eq!(corr.anchor_count, 4);
        assert!((corr.clock_slope - true_slope).abs() < 1e-6);
        assert!((corr.clock_intercept_ms - base_utc as f64).abs() < 2.0);
        assert!(corr.clock_rms_ms < 1.0);
    }

    #[test]
    fn tier1_falls_back_to_unit_slope_when_gps_regression_is_non_physical() {
        let base_utc = utc_ms(2027, 4, 12, 14, 0, 0, 0);
        let samples = vec![
            ingest::clock::GpsTimeSample {
                ticks_ms: 1_000,
                utc_ms: base_utc + 1_000,
            },
            ingest::clock::GpsTimeSample {
                ticks_ms: 2_000,
                utc_ms: base_utc + 5_000,
            },
        ];

        let corr =
            ingest::clock::ClockCorrelator::correlate_from_anchors(1_000, &samples, &[], None, 0);

        assert_eq!(corr.confidence, ingest::clock::ClockConfidence::GpsSynced);
        assert_eq!(corr.clock_slope, 1.0);
    }

    #[test]
    fn tier2_rtc_rejects_corrupt_rtc_anchor_among_valid_files() {
        let base_utc = utc_ms(2027, 4, 12, 15, 0, 0, 0);
        let rtc_anchors = vec![
            ingest::clock::RtcAnchor {
                ticks_ms: 60_000,
                rtc_utc_ms: base_utc + 60_000,
            },
            ingest::clock::RtcAnchor {
                ticks_ms: 120_000,
                rtc_utc_ms: base_utc + 120_000,
            },
            // Corrupt RTC filename shifted by 2 hours.
            ingest::clock::RtcAnchor {
                ticks_ms: 180_000,
                rtc_utc_ms: base_utc + 180_000 + 7_200_000,
            },
            ingest::clock::RtcAnchor {
                ticks_ms: 240_000,
                rtc_utc_ms: base_utc + 240_000,
            },
        ];

        let corr = ingest::clock::ClockCorrelator::correlate_from_anchors(
            1_000,
            &[],
            &rtc_anchors,
            None,
            0,
        );

        assert_eq!(
            corr.confidence,
            ingest::clock::ClockConfidence::RtcEstimated
        );
        assert_eq!(corr.anchor_count, 3);
        assert_eq!(corr.clock_slope, 1.0);
        assert!((corr.clock_intercept_ms - base_utc as f64).abs() < 1e-6);
        assert!(corr.clock_rms_ms < 1e-6);
    }

    #[test]
    fn tier3_mtime_fallback_and_non_overlapping_epochs() {
        let db = minimal_gps_superdbc();
        let mtime = utc_ms(2027, 4, 12, 16, 0, 0, 0);

        let frames_bytes: Vec<u8> = [
            ingest::RawFrame::new(1_000, 0x100, 0, [0; 8]).expect("valid frame"),
            ingest::RawFrame::new(11_000, 0x100, 0, [0; 8]).expect("valid frame"),
            // Second boot in the same log-0.log sharing identical file mtime.
            ingest::RawFrame::new(500, 0x100, 0, [0; 8]).expect("valid frame"),
            ingest::RawFrame::new(5_500, 0x100, 0, [0; 8]).expect("valid frame"),
        ]
        .iter()
        .flat_map(|f| bytemuck::bytes_of(f).iter().copied())
        .collect();

        let stitched = ingest::stitcher::stitch_logs(&[ingest::LogFileInput {
            file_name: "log-0.log",
            bytes: &frames_bytes,
            mtime_unix_ms: Some(mtime),
        }]);
        assert_eq!(stitched.epochs.len(), 2);

        let correlations = ingest::clock::ClockCorrelator::correlate_epochs(
            &stitched.epochs,
            &stitched.files,
            &db,
            0,
        );
        assert_eq!(correlations.len(), 2);
        assert_eq!(
            correlations[0].confidence,
            ingest::clock::ClockConfidence::FileMtimeEstimated
        );
        assert_eq!(
            correlations[1].confidence,
            ingest::clock::ClockConfidence::FileMtimeEstimated
        );

        let epoch0_end = correlations[0].ticks_to_utc_ms(11_000);
        let epoch1_start = correlations[1].ticks_to_utc_ms(500);
        assert_eq!(epoch0_end, mtime + 10_000);
        assert_eq!(epoch1_start, epoch0_end + 1_000);
    }

    #[test]
    fn extracts_gps_time_frames_from_superdbc_and_skips_invalid_dates() {
        let db = minimal_gps_superdbc();
        let raw_bytes: Vec<u8> = [
            // Invalid uninitialized GPS date (year=0, month=0, day=0).
            encode_gps_frame(500, 0, 0, 0, 0, 0, 0, 0),
            encode_gps_frame(1_000, 27, 4, 12, 14, 30, 0, 0),
            encode_gps_frame(2_000, 27, 4, 12, 14, 30, 1, 0),
            encode_gps_frame(3_000, 27, 4, 12, 14, 30, 2, 0),
        ]
        .iter()
        .flat_map(|f| bytemuck::bytes_of(f).iter().copied())
        .collect();

        let stitched = ingest::stitcher::stitch_logs(&[ingest::LogFileInput {
            file_name: "log-0.log",
            bytes: &raw_bytes,
            mtime_unix_ms: None,
        }]);
        assert_eq!(stitched.epochs.len(), 1);

        let corr = ingest::clock::ClockCorrelator::correlate_epoch(
            &stitched.epochs[0],
            &stitched.files,
            &db,
            0,
        );
        assert_eq!(corr.confidence, ingest::clock::ClockConfidence::GpsSynced);
        assert_eq!(corr.anchor_count, 3);
        assert_eq!(
            corr.ticks_to_utc_ms(1_000),
            utc_ms(2027, 4, 12, 14, 30, 0, 0)
        );
        assert!(corr.clock_rms_ms < 1e-6);
    }
}
