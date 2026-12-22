use crate::{annotation, ingest, superdbc};
use std::{collections::BTreeMap, f64};

const SPEED_THRESHOLD_MPS: f64 = 1.0;
const MIN_STINT_DURATION_MS: i64 = 5_000;
const STOP_DEBOUNCE_MS: i64 = 10_000;

/// Motor RPM per m/s for RPM fallback: `(60 * gear_ratio) / (2 * pi * wheel_radius_m)`.
/// Uses 12.51:1 and 8 in (= 0.2032 m) wheel radius.
const MOTOR_RPM_PER_MPS: f64 = (60.0 * 12.51) / (2.0 * f64::consts::PI * 0.2032);

struct ActiveStint {
    start_ms: i64,
    last_moving_ms: i64,
    peak_mps: f64,
}

pub fn detect_partition_stints(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let speed_samples = extract_speed_samples(partition, database);
    detect_motion_stints(&speed_samples, partition_id, day_id, updated_at_ms)
}

/// Hysteresis to prevent brief stops from splitting a continuous run,
/// and really short stints are discarded (likely noise).
fn detect_motion_stints(
    speed_samples: &[(i64, f64)],
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();
    let mut active: Option<ActiveStint> = None;

    let mut finish_stint = |stint: ActiveStint| {
        let duration_ms = stint.last_moving_ms.saturating_sub(stint.start_ms);
        if duration_ms < MIN_STINT_DURATION_MS {
            return;
        }
        let stint_idx = annotations.len() + 1;
        annotations.push(annotation::Annotation {
            annotation_id: format!("auto_stint_{partition_id}_{}", stint.start_ms),
            day_id: day_id.to_owned(),
            start_utc_ms: stint.start_ms,
            end_utc_ms: Some(stint.last_moving_ms),
            source: annotation::AnnotationSource::Auto,
            category: annotation::CATEGORY_DRIVING_STINT.to_owned(),
            severity: None,
            label: format!("Driving Stint #{stint_idx}"),
            notes: format!(
                "Auto-detected motion stint ({:.1}s, peak {:.1} m/s)",
                duration_ms as f64 / 1000.0,
                stint.peak_mps
            ),
            updated_at_ms,
            deleted: false,
        });
    };

    for &(utc_ms, speed_mps) in speed_samples {
        if !speed_mps.is_finite() {
            continue;
        }
        let speed_abs = speed_mps.abs();
        match active.as_mut() {
            Some(stint) if utc_ms.saturating_sub(stint.last_moving_ms) > STOP_DEBOUNCE_MS => {
                if let Some(done) = active.take() {
                    finish_stint(done);
                }
                if speed_abs > SPEED_THRESHOLD_MPS {
                    active = Some(ActiveStint {
                        start_ms: utc_ms,
                        last_moving_ms: utc_ms,
                        peak_mps: speed_abs,
                    });
                }
            }
            Some(stint) if speed_abs > SPEED_THRESHOLD_MPS => {
                stint.last_moving_ms = utc_ms;
                stint.peak_mps = stint.peak_mps.max(speed_abs);
            }
            None if speed_abs > SPEED_THRESHOLD_MPS => {
                active = Some(ActiveStint {
                    start_ms: utc_ms,
                    last_moving_ms: utc_ms,
                    peak_mps: speed_abs,
                });
            }
            _ => {}
        }
    }

    if let Some(done) = active {
        finish_stint(done);
    }

    annotations
}

/// Prefer (in order):
/// - canonical `gps.speed`
/// - canonical inverter `*.actual_speed` RPM
fn extract_speed_samples(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
) -> Vec<(i64, f64)> {
    if let Some(raw_name) = database.resolve_canonical("gps.speed")
        && let Some(column) = partition.columns.get(raw_name)
    {
        let unit = database
            .signal_by_raw_name(raw_name)
            .map(superdbc::message::SignalDefinition::unit)
            .unwrap_or("");
        if let Some(scale) = speed_unit_to_mps_factor(unit) {
            let gps_samples: Vec<(i64, f64)> = column
                .samples
                .iter()
                .filter(|sample| sample.value.is_finite())
                .map(|sample| (sample.utc_ms, sample.value * scale))
                .collect();
            if gps_samples
                .iter()
                .any(|&(_, speed)| speed.abs() > SPEED_THRESHOLD_MPS)
            {
                return gps_samples;
            }
        } else {
            log::warn!(
                "Skipping canonical gps.speed signal {raw_name} with unrecognized unit {unit:?}"
            );
        }
    }

    // Average across all inverters in 100 ms buckets so unsynchronized frames don't interleave.
    let mut motor_buckets: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
    for (canonical, raw_name) in database.canonical_signals() {
        if !canonical.ends_with(".actual_speed") {
            continue;
        }
        let Some(column) = partition.columns.get(raw_name) else {
            continue;
        };
        for sample in &column.samples {
            if !sample.value.is_finite() {
                continue;
            }
            let bucket_ms =
                sample.utc_ms.div_euclid(ingest::BUCKET_10HZ_MS) * ingest::BUCKET_10HZ_MS;
            let entry = motor_buckets.entry(bucket_ms).or_insert((0.0, 0));
            entry.0 += sample.value.abs() / MOTOR_RPM_PER_MPS;
            entry.1 += 1;
        }
    }

    motor_buckets
        .into_iter()
        .map(|(bucket_ms, (sum_mps, count))| (bucket_ms, sum_mps / (count as f64)))
        .collect()
}

fn speed_unit_to_mps_factor(unit: &str) -> Option<f64> {
    match unit.trim().to_ascii_lowercase().as_str() {
        "m/s" | "mps" => Some(1.0),
        "km/h" | "kph" => Some(1.0 / 3.6),
        "mph" => Some(0.44704),
        "kn" | "kt" | "kts" | "knots" => Some(0.514444),
        "rpm" => Some(1.0 / MOTOR_RPM_PER_MPS),
        _ => None,
    }
}
