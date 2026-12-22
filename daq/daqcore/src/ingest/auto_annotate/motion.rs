use crate::{annotation, ingest, superdbc};
use std::collections::BTreeMap;

const SPEED_THRESHOLD_MPS: f64 = 1.0;
const MIN_STINT_DURATION_MS: i64 = 5_000;
const STOP_DEBOUNCE_MS: i64 = 10_000;

/// Approximate motor-shaft RPM per m/s used when only motor or wheel RPM is available.
const MOTOR_RPM_PER_MPS: f64 = 550.0;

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

/// Hysteresis (`STOP_DEBOUNCE_MS`) prevents brief stops from splitting a continuous run,
/// and stints shorter than `MIN_STINT_DURATION_MS` are discarded as noise.
fn detect_motion_stints(
    speed_samples: &[(i64, f64)],
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();
    let mut candidate_start_ms: Option<i64> = None;
    let mut last_moving_ms = 0i64;
    let mut max_speed_mps = 0.0f64;

    let mut emit_if_valid = |start_ms: i64, end_ms: i64, peak_mps: f64| {
        let duration_ms = end_ms.saturating_sub(start_ms);
        if duration_ms < MIN_STINT_DURATION_MS {
            return;
        }
        let stint_idx = annotations.len() + 1;
        annotations.push(annotation::Annotation {
            annotation_id: format!("auto_stint_{partition_id}_{start_ms}"),
            day_id: day_id.to_owned(),
            start_utc_ms: start_ms,
            end_utc_ms: Some(end_ms),
            source: annotation::AnnotationSource::Auto,
            category: annotation::CATEGORY_DRIVING_STINT.to_owned(),
            severity: None,
            label: format!("Driving Stint #{stint_idx}"),
            notes: format!(
                "Auto-detected motion stint ({:.1}s, peak {:.1} m/s)",
                duration_ms as f64 / 1000.0,
                peak_mps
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
        match candidate_start_ms {
            None => {
                if speed_abs > SPEED_THRESHOLD_MPS {
                    candidate_start_ms = Some(utc_ms);
                    last_moving_ms = utc_ms;
                    max_speed_mps = speed_abs;
                }
            }
            Some(start_ms) => {
                if speed_abs > SPEED_THRESHOLD_MPS {
                    last_moving_ms = utc_ms;
                    max_speed_mps = max_speed_mps.max(speed_abs);
                } else if utc_ms.saturating_sub(last_moving_ms) > STOP_DEBOUNCE_MS {
                    emit_if_valid(start_ms, last_moving_ms, max_speed_mps);
                    candidate_start_ms = None;
                    max_speed_mps = 0.0;
                }
            }
        }
    }

    if let Some(start_ms) = candidate_start_ms {
        emit_if_valid(start_ms, last_moving_ms, max_speed_mps);
    }

    annotations
}

/// Prefer direct ground/wheel speed (`gps.speed` or `m/s`/`km/h` speed channels), falling back
/// to motor or wheel RPM when no moving ground-speed channel is present.
fn extract_speed_samples(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
) -> Vec<(i64, f64)> {
    let mut direct_mps = Vec::new();
    let mut fallback_rpm = Vec::new();
    let mut grouped_rpm_frames: BTreeMap<(&str, u32), (i64, f64, usize)> = BTreeMap::new();

    let canonical_gps_speed = database.resolve_canonical("gps.speed");
    if let Some(raw_name) = canonical_gps_speed
        && let Some(column) = partition.columns.get(raw_name)
    {
        let unit = signal_unit(database.signal_by_raw_name(raw_name));
        push_speed_column(column, unit, &mut direct_mps, &mut fallback_rpm);
    }

    for (raw_signal, column) in &partition.columns {
        if canonical_gps_speed == Some(raw_signal.as_str()) {
            continue;
        }
        let Some((msg_name, sig_name)) = raw_signal.split_once('.') else {
            continue;
        };

        let sig_def = database.signal_by_raw_name(raw_signal);
        let is_canonical_motor_speed = sig_def
            .and_then(superdbc::message::SignalDefinition::canonical)
            .is_some_and(|canonical| canonical.ends_with(".actual_speed"));

        if raw_signal == "gps_speed_heading.gps_speed" {
            push_speed_column(
                column,
                signal_unit(sig_def),
                &mut direct_mps,
                &mut fallback_rpm,
            );
        } else if msg_name == "wheel_speeds" || msg_name == "motor_speeds" {
            for sample in &column.samples {
                if !sample.value.is_finite() {
                    continue;
                }
                let entry = grouped_rpm_frames
                    .entry((msg_name, sample.frame_idx))
                    .or_insert((sample.utc_ms, 0.0, 0));
                entry.1 += sample.value.abs();
                entry.2 += 1;
            }
        } else if is_canonical_motor_speed
            || (msg_name.ends_with("_CRIT") && sig_name == "AMK_ActualSpeed")
        {
            for sample in &column.samples {
                if sample.value.is_finite() {
                    fallback_rpm.push((sample.utc_ms, sample.value.abs() / MOTOR_RPM_PER_MPS));
                }
            }
        } else if msg_name.contains("speed")
            && (sig_name.contains("speed") || sig_name.contains("mps"))
        {
            push_speed_column(
                column,
                signal_unit(sig_def),
                &mut direct_mps,
                &mut fallback_rpm,
            );
        }
    }

    for (_, (utc_ms, sum_rpm, count)) in grouped_rpm_frames {
        if count > 0 {
            let avg_rpm = sum_rpm / (count as f64);
            fallback_rpm.push((utc_ms, avg_rpm / MOTOR_RPM_PER_MPS));
        }
    }

    direct_mps.sort_by_key(|&(utc_ms, _)| utc_ms);
    fallback_rpm.sort_by_key(|&(utc_ms, _)| utc_ms);

    if direct_mps
        .iter()
        .any(|&(_, speed)| speed.is_finite() && speed.abs() > SPEED_THRESHOLD_MPS)
    {
        direct_mps
    } else if !fallback_rpm.is_empty() {
        fallback_rpm
    } else {
        direct_mps
    }
}

fn signal_unit(sig_def: Option<&superdbc::message::SignalDefinition>) -> &str {
    sig_def
        .map(superdbc::message::SignalDefinition::unit)
        .unwrap_or("")
}

fn push_speed_column(
    column: &ingest::decode::DecodedSignalColumn,
    unit: &str,
    direct_mps: &mut Vec<(i64, f64)>,
    fallback_rpm: &mut Vec<(i64, f64)>,
) {
    for sample in &column.samples {
        if !sample.value.is_finite() {
            continue;
        }
        if unit.eq_ignore_ascii_case("rpm") {
            fallback_rpm.push((sample.utc_ms, sample.value.abs() / MOTOR_RPM_PER_MPS));
        } else if unit.eq_ignore_ascii_case("km/h") || unit.eq_ignore_ascii_case("kph") {
            direct_mps.push((sample.utc_ms, sample.value / 3.6));
        } else {
            direct_mps.push((sample.utc_ms, sample.value));
        }
    }
}
