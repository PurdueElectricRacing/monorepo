use crate::{ingest, superdbc};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const SPEED_THRESHOLD_MPS: f64 = 1.0;
pub const MIN_STINT_DURATION_MS: i64 = 5_000;
pub const STOP_DEBOUNCE_MS: i64 = 10_000;
pub const CATEGORY_DRIVING_STINT: &str = "driving_stint";
pub const CATEGORY_FAULT: &str = "fault";

/// Approximate motor-shaft RPM per m/s used when only motor or wheel RPM is available.
const MOTOR_RPM_PER_MPS: f64 = 550.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationSource {
    Auto,
    Manual,
}

impl AnnotationSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FaultSeverity {
    Warning,
    Error,
    Fatal,
}

impl FaultSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Fatal => "fatal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "warning" | "warn" => Some(Self::Warning),
            "error" => Some(Self::Error),
            "fatal" => Some(Self::Fatal),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Warning => "WARN",
            Self::Error => "ERROR",
            Self::Fatal => "FATAL",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Warning => "Warning",
            Self::Error => "Error",
            Self::Fatal => "Fatal",
        }
    }

    /// Infer severity from known firmware fault naming when no explicit severity is supplied.
    pub fn resolve_for_signal(signal_id: &str, explicit: Option<Self>) -> Option<Self> {
        if let Some(severity) = explicit {
            return Some(severity);
        }

        let (msg_name, sig_name) = signal_id.split_once('.').unwrap_or(("", signal_id));
        let sig_upper = sig_name.to_ascii_uppercase();
        if sig_upper.starts_with("SDC") && !sig_upper.ends_with("_SWITCH_FAULT") {
            return Some(Self::Fatal);
        }

        match sig_name {
            "PACK_WARM"
            | "PACK_FULL"
            | "PACK_EMPTY"
            | "APPS_BRAKE"
            | "v_noncrit"
            | "front_driveline_rail"
            | "rear_driveline_rail"
            | "bullet_rail"
            | "lv_critical_low"
            | "lv_getting_low"
            | "lv_batt_fifty"
            | "GPS_INVALID_FIX"
            | "GPS_WEAK_FIX"
            | "GPS_INVALID_UTC"
            | "No_GPS_Fix"
            | "Yes_GPS_Fix" => return Some(Self::Warning),
            "PACK_OVERTEMP"
            | "PACK_COLD"
            | "IMD"
            | "BMS_DISCONNECTED"
            | "CELL_UNDERVOLTAGE"
            | "CELL_OVERVOLTAGE"
            | "APPS_wiring_t1"
            | "APPS_wiring_t2"
            | "APPS_IMPLAUSIBLE"
            | "BSE"
            | "bspd"
            | "PRECHARGE_INCOMPLETE"
            | "dash_rail"
            | "abox_rail"
            | "main_rail"
            | "v_crit" => return Some(Self::Error),
            _ if sig_upper.ends_with("_SWITCH_FAULT") => return Some(Self::Error),
            _ => {}
        }

        if !msg_name.is_empty() && is_fault_flag_signal(msg_name, sig_name) {
            return Some(Self::Error);
        }

        None
    }
}

/// Point (`end_utc_ms == None`) or interval annotation aligned with the `annotations` table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Annotation {
    pub annotation_id: String,
    pub day_id: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: Option<i64>,
    pub source: AnnotationSource,
    pub category: String,
    pub severity: Option<FaultSeverity>,
    pub label: String,
    pub notes: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

impl Annotation {
    pub fn fault_signal_id(&self) -> Option<&str> {
        if self.category != CATEGORY_FAULT {
            return None;
        }
        Some(
            self.label
                .strip_prefix("Fault: ")
                .unwrap_or(self.label.as_str())
                .trim(),
        )
    }
}

/// Match fault or error flag channels while excluding multiplexed event/sync wrapper fields.
pub fn is_fault_flag_signal(msg_name: &str, sig_name: &str) -> bool {
    let msg_lower = msg_name.to_ascii_lowercase();
    let sig_lower = sig_name.to_ascii_lowercase();

    // `*_fault_event` and legacy multiplexed `fault_sync_*` carry fault indices instead of flags.
    if msg_lower.ends_with("_fault_event")
        || msg_lower.starts_with("fault_sync_")
        || matches!(sig_lower.as_str(), "idx" | "latched" | "val" | "state")
        || sig_lower.contains("errorreset")
        || sig_lower.contains("error_reset")
    {
        return false;
    }

    if msg_lower.ends_with("_fault_sync")
        || msg_lower.contains("fault")
        || msg_lower.contains("_err")
    {
        return true;
    }

    sig_lower.contains("fault")
        || sig_lower.contains("error")
        || sig_lower == "berror"
        || sig_lower.ends_with("_pec")
}

/// Detect driving stints from time-sorted `(utc_ms, speed_mps)` samples.
///
/// Hysteresis (`STOP_DEBOUNCE_MS`) prevents brief stops from splitting a continuous run,
/// and stints shorter than `MIN_STINT_DURATION_MS` are discarded as noise.
pub fn detect_motion_stints(
    speed_samples: &[(i64, f64)],
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<Annotation> {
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
        annotations.push(Annotation {
            annotation_id: format!("auto_stint_{partition_id}_{start_ms}"),
            day_id: day_id.to_owned(),
            start_utc_ms: start_ms,
            end_utc_ms: Some(end_ms),
            source: AnnotationSource::Auto,
            category: CATEGORY_DRIVING_STINT.to_owned(),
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

/// Extract a time-sorted `(utc_ms, speed_mps)` series from a decoded partition.
///
/// Prefers direct ground/wheel speed (`gps.speed` or `m/s`/`km/h` speed channels), falling back
/// to motor or wheel RPM when no moving ground-speed channel is present.
pub fn extract_speed_samples(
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
        let unit = database
            .signal_by_raw_name(raw_name)
            .map(superdbc::message::SignalDefinition::unit)
            .unwrap_or("");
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
            let unit = sig_def
                .map(superdbc::message::SignalDefinition::unit)
                .unwrap_or("");
            push_speed_column(column, unit, &mut direct_mps, &mut fallback_rpm);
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
            let unit = sig_def
                .map(superdbc::message::SignalDefinition::unit)
                .unwrap_or("");
            push_speed_column(column, unit, &mut direct_mps, &mut fallback_rpm);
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FaultMeta<'a> {
    pub severity: Option<FaultSeverity>,
    pub description: &'a str,
}

pub fn build_fault_annotation(
    id_key: &str,
    display_label: &str,
    start_utc_ms: i64,
    end_utc_ms: Option<i64>,
    day_id: &str,
    updated_at_ms: i64,
    meta: FaultMeta<'_>,
) -> Annotation {
    let severity = meta
        .severity
        .or_else(|| FaultSeverity::resolve_for_signal(id_key, None))
        .unwrap_or(FaultSeverity::Error);
    let badge = severity.badge();
    let desc_trimmed = meta.description.trim();
    let notes = if !desc_trimmed.is_empty() && desc_trimmed != display_label {
        format!("[{badge}] {desc_trimmed} — Auto-detected fault transition on {display_label}")
    } else {
        format!("[{badge}] Auto-detected fault transition on {display_label}")
    };

    Annotation {
        annotation_id: format!("auto_fault_{id_key}_{start_utc_ms}"),
        day_id: day_id.to_owned(),
        start_utc_ms,
        end_utc_ms,
        source: AnnotationSource::Auto,
        category: CATEGORY_FAULT.to_owned(),
        severity: Some(severity),
        label: format!("Fault: {display_label}"),
        notes,
        updated_at_ms,
        deleted: false,
    }
}

/// Detect `0 -> non-zero` fault intervals for a time-sorted `(utc_ms, raw_int)` fault flag series.
pub fn detect_signal_fault_transitions(
    signal_id: &str,
    samples: &[(i64, i64)],
    day_id: &str,
    updated_at_ms: i64,
    meta: FaultMeta<'_>,
) -> Vec<Annotation> {
    detect_fault_transitions_iter(
        signal_id,
        samples.iter().copied(),
        day_id,
        updated_at_ms,
        meta,
    )
}

fn detect_fault_transitions_iter<I>(
    signal_id: &str,
    samples: I,
    day_id: &str,
    updated_at_ms: i64,
    meta: FaultMeta<'_>,
) -> Vec<Annotation>
where
    I: IntoIterator<Item = (i64, i64)>,
{
    let resolved_meta = FaultMeta {
        severity: meta
            .severity
            .or_else(|| FaultSeverity::resolve_for_signal(signal_id, None)),
        description: meta.description,
    };

    let mut annotations = Vec::new();
    let mut prev_val = 0i64;
    let mut active_start_ms: Option<i64> = None;
    let mut last_ts_ms = 0i64;

    for (utc_ms, raw_int) in samples {
        last_ts_ms = utc_ms;
        match (prev_val, active_start_ms) {
            (0, None) if raw_int != 0 => {
                active_start_ms = Some(utc_ms);
            }
            (_, Some(start_ms)) if raw_int == 0 => {
                annotations.push(build_fault_annotation(
                    signal_id,
                    signal_id,
                    start_ms,
                    Some(utc_ms),
                    day_id,
                    updated_at_ms,
                    resolved_meta,
                ));
                active_start_ms = None;
            }
            _ => {}
        }
        prev_val = raw_int;
    }

    if let Some(start_ms) = active_start_ms {
        let end_ms = Some(last_ts_ms.max(start_ms));
        annotations.push(build_fault_annotation(
            signal_id,
            signal_id,
            start_ms,
            end_ms,
            day_id,
            updated_at_ms,
            resolved_meta,
        ));
    }

    annotations
}

/// Detect `0 -> non-zero` transitions in `*_fault_event` messages by joining `.idx` and `.state`
/// columns on `frame_idx`.
pub fn detect_fault_event_messages(
    partition: &ingest::decode::DecodedPartition,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<Annotation> {
    let mut event_messages = BTreeSet::new();
    for raw_signal in partition.columns.keys() {
        let Some((msg_name, _)) = raw_signal.split_once('.') else {
            continue;
        };
        if msg_name.to_ascii_lowercase().ends_with("_fault_event") {
            event_messages.insert(msg_name);
        }
    }

    let mut annotations = Vec::new();
    let mut prev_state_by_fault: HashMap<String, i64> = HashMap::new();

    for msg_name in event_messages {
        let idx_key = format!("{msg_name}.idx");
        let state_key = format!("{msg_name}.state");
        let (Some(idx_col), Some(state_col)) = (
            partition.columns.get(&idx_key),
            partition.columns.get(&state_key),
        ) else {
            continue;
        };

        let state_by_frame: HashMap<u32, i64> = state_col
            .samples
            .iter()
            .map(|sample| (sample.frame_idx, sample.raw_int))
            .collect();

        for idx_sample in &idx_col.samples {
            let Some(&state) = state_by_frame.get(&idx_sample.frame_idx) else {
                continue;
            };
            let fault_label = idx_sample
                .enum_label
                .clone()
                .unwrap_or_else(|| format!("idx_{}", idx_sample.raw_int));
            let id_key = format!("{msg_name}.{fault_label}");
            let prev = prev_state_by_fault
                .insert(id_key.clone(), state)
                .unwrap_or(0);

            if prev == 0 && state != 0 {
                annotations.push(build_fault_annotation(
                    &id_key,
                    &fault_label,
                    idx_sample.utc_ms,
                    None,
                    day_id,
                    updated_at_ms,
                    FaultMeta::default(),
                ));
            }
        }
    }

    annotations
}

/// Generate all deterministic `source = "auto"` driving-stint and fault annotations for a partition.
pub fn auto_annotate_partition(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<Annotation> {
    let speed_samples = extract_speed_samples(partition, database);
    let mut annotations = detect_motion_stints(&speed_samples, partition_id, day_id, updated_at_ms);

    for (raw_signal, column) in &partition.columns {
        let Some((msg_name, sig_name)) = raw_signal.split_once('.') else {
            continue;
        };
        if !(column.is_fault_flag || is_fault_flag_signal(msg_name, sig_name)) {
            continue;
        }
        let description = database
            .signal_by_raw_name(raw_signal)
            .map(superdbc::message::SignalDefinition::description)
            .unwrap_or("");
        annotations.extend(detect_fault_transitions_iter(
            raw_signal,
            column
                .samples
                .iter()
                .map(|sample| (sample.utc_ms, sample.raw_int)),
            day_id,
            updated_at_ms,
            FaultMeta {
                severity: None,
                description,
            },
        ));
    }

    annotations.extend(detect_fault_event_messages(
        partition,
        day_id,
        updated_at_ms,
    ));

    annotations.sort_by(|a, b| {
        a.start_utc_ms
            .cmp(&b.start_utc_ms)
            .then_with(|| a.annotation_id.cmp(&b.annotation_id))
    });

    annotations
}

#[cfg(test)]
mod tests {
    use crate::{ingest, superdbc};
    use std::collections::BTreeMap;

    fn test_database() -> superdbc::database::Database {
        let json = r#"{
            "content_hash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "versions": {
                "schema_version": "1.2",
                "hash": "test123"
            },
            "buses": {
                "VCAN": {
                    "bus_id": 0,
                    "baud_rate": 500000,
                    "nodes": [
                        { "name": "TV", "is_external": false },
                        { "name": "A_BOX", "is_external": false },
                        { "name": "MAIN", "is_external": false }
                    ],
                    "messages": [
                        {
                            "id": 100,
                            "is_extended_id": false,
                            "message_name": "gps_kinematics",
                            "transmitter": "TV",
                            "receivers": ["MAIN"],
                            "length_bytes": 4,
                            "nominal_period_ms": 100,
                            "priority": 2,
                            "description": "GPS speed",
                            "signals": [
                                {
                                    "signal_name": "ground_speed",
                                    "description": "Ground speed",
                                    "data_type": "uint16_t",
                                    "raw_type": "unsigned",
                                    "start_bit": 0,
                                    "bit_length": 16,
                                    "byte_order": "little_endian",
                                    "scale": 0.1,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "km/h",
                                    "choices": null,
                                    "display_format": "1f",
                                    "canonical": "gps.speed"
                                }
                            ]
                        },
                        {
                            "id": 101,
                            "is_extended_id": false,
                            "message_name": "inv_fl_crit",
                            "transmitter": "TV",
                            "receivers": ["MAIN"],
                            "length_bytes": 2,
                            "nominal_period_ms": 20,
                            "priority": 1,
                            "description": "Inverter feedback",
                            "signals": [
                                {
                                    "signal_name": "speed_rpm",
                                    "description": "Motor speed",
                                    "data_type": "int16_t",
                                    "raw_type": "signed",
                                    "start_bit": 0,
                                    "bit_length": 16,
                                    "byte_order": "little_endian",
                                    "scale": 1.0,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "rpm",
                                    "choices": null,
                                    "display_format": "integer",
                                    "canonical": "inv.fl.actual_speed"
                                }
                            ]
                        },
                        {
                            "id": 102,
                            "is_extended_id": false,
                            "message_name": "a_box_fault_sync",
                            "transmitter": "A_BOX",
                            "receivers": ["MAIN"],
                            "length_bytes": 1,
                            "nominal_period_ms": 100,
                            "priority": 1,
                            "description": "A_BOX fault flags",
                            "signals": [
                                {
                                    "signal_name": "PACK_WARM",
                                    "description": "Pack warm (>50C)",
                                    "data_type": "bool",
                                    "raw_type": "unsigned",
                                    "start_bit": 0,
                                    "bit_length": 1,
                                    "byte_order": "little_endian",
                                    "scale": 1.0,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "",
                                    "choices": null,
                                    "display_format": null,
                                    "canonical": null
                                }
                            ]
                        }
                    ]
                }
            }
        }"#;
        superdbc::database::Database::from_json(json).expect("valid test SuperDBC JSON")
    }

    fn make_sample(
        frame_idx: u32,
        utc_ms: i64,
        value: f64,
        raw_int: i64,
        enum_label: Option<&str>,
    ) -> ingest::decode::DecodedSample {
        ingest::decode::DecodedSample {
            frame_idx,
            utc_ms,
            ticks_ms: utc_ms.max(0) as u32,
            value,
            raw_int,
            enum_label: enum_label.map(str::to_owned),
        }
    }

    fn make_partition(
        columns: BTreeMap<String, ingest::decode::DecodedSignalColumn>,
    ) -> ingest::decode::DecodedPartition {
        ingest::decode::DecodedPartition {
            start_utc_ms: 0,
            end_utc_ms: 60_000,
            frame_count: 100,
            source_file_indices: vec![0],
            columns,
        }
    }

    #[test]
    fn motion_stint_detector_debounce_and_min_duration() {
        let samples = vec![
            (0, 0.0),
            (1_000, 2.5),
            (4_000, 2.5),
            (5_000, 0.0),
            (16_000, 0.0),
            (20_000, 8.0),
            (24_000, f64::NAN),
            (26_000, 8.5),
            (27_000, 0.2),
            (30_000, 0.0),
            (31_000, 12.0),
            (36_000, 10.0),
            (37_000, 0.0),
            (48_000, 0.0),
        ];

        let stints =
            ingest::auto_annotate::detect_motion_stints(&samples, "epoch_1", "2027-04-12", 100);
        assert_eq!(stints.len(), 1);
        assert_eq!(stints[0].annotation_id, "auto_stint_epoch_1_20000");
        assert_eq!(stints[0].day_id, "2027-04-12");
        assert_eq!(
            stints[0].source,
            ingest::auto_annotate::AnnotationSource::Auto
        );
        assert_eq!(
            stints[0].category,
            ingest::auto_annotate::CATEGORY_DRIVING_STINT
        );
        assert_eq!(stints[0].severity, None);
        assert_eq!(stints[0].start_utc_ms, 20_000);
        assert_eq!(stints[0].end_utc_ms, Some(36_000));
        assert_eq!(stints[0].label, "Driving Stint #1");
    }

    #[test]
    fn speed_extraction_prefers_canonical_gps_and_falls_back_to_rpm() {
        let database = test_database();

        let mut cols_with_gps = BTreeMap::new();
        cols_with_gps.insert(
            "gps_kinematics.ground_speed".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                is_fault_flag: false,
                samples: vec![
                    make_sample(0, 1_000, 36.0, 360, None),
                    make_sample(1, 2_000, 72.0, 720, None),
                ],
            },
        );
        cols_with_gps.insert(
            "inv_fl_crit.speed_rpm".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                is_fault_flag: false,
                samples: vec![make_sample(0, 1_000, 1_100.0, 1_100, None)],
            },
        );

        let speeds =
            ingest::auto_annotate::extract_speed_samples(&make_partition(cols_with_gps), &database);
        assert_eq!(speeds.len(), 2);
        assert!((speeds[0].1 - 10.0).abs() < 1e-6);
        assert!((speeds[1].1 - 20.0).abs() < 1e-6);

        let mut cols_rpm_only = BTreeMap::new();
        cols_rpm_only.insert(
            "gps_kinematics.ground_speed".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                is_fault_flag: false,
                samples: vec![make_sample(0, 1_000, 0.0, 0, None)],
            },
        );
        cols_rpm_only.insert(
            "inv_fl_crit.speed_rpm".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                is_fault_flag: false,
                samples: vec![make_sample(0, 1_000, -1_100.0, -1_100, None)],
            },
        );

        let fallback =
            ingest::auto_annotate::extract_speed_samples(&make_partition(cols_rpm_only), &database);
        assert_eq!(fallback.len(), 1);
        assert!((fallback[0].1 - 2.0).abs() < 1e-6);
    }

    #[test]
    fn fault_transition_detector_and_severity_resolution() {
        let samples = vec![
            (1_000, 0),
            (2_000, 0),
            (3_000, 1),
            (4_000, 1),
            (5_000, 0),
            (6_000, 0),
            (7_000, 1),
            (8_000, 1),
        ];

        let faults = ingest::auto_annotate::detect_signal_fault_transitions(
            "main_module_fault_sync.SDC1_IMD",
            &samples,
            "2027-04-12",
            100,
            ingest::auto_annotate::FaultMeta::default(),
        );
        assert_eq!(faults.len(), 2);
        assert_eq!(
            faults[0].annotation_id,
            "auto_fault_main_module_fault_sync.SDC1_IMD_3000"
        );
        assert_eq!(faults[0].category, ingest::auto_annotate::CATEGORY_FAULT);
        assert_eq!(faults[0].start_utc_ms, 3_000);
        assert_eq!(faults[0].end_utc_ms, Some(5_000));
        assert_eq!(
            faults[0].severity,
            Some(ingest::auto_annotate::FaultSeverity::Fatal)
        );
        assert_eq!(
            faults[0].fault_signal_id(),
            Some("main_module_fault_sync.SDC1_IMD")
        );
        assert_eq!(faults[1].start_utc_ms, 7_000);
        assert_eq!(faults[1].end_utc_ms, Some(8_000));

        assert!(!ingest::auto_annotate::is_fault_flag_signal(
            "INVA_SET",
            "AMK_Control_bErrorReset"
        ));
        assert!(!ingest::auto_annotate::is_fault_flag_signal(
            "main_module_fault_event",
            "state"
        ));
        assert!(ingest::auto_annotate::is_fault_flag_signal(
            "INVA_INFO",
            "AMK_Status_bError"
        ));

        let warn_faults = ingest::auto_annotate::detect_signal_fault_transitions(
            "a_box_fault_sync.PACK_WARM",
            &samples,
            "2027-04-12",
            100,
            ingest::auto_annotate::FaultMeta {
                severity: Some(ingest::auto_annotate::FaultSeverity::Warning),
                description: "Pack warm (>50C)",
            },
        );
        assert_eq!(
            warn_faults[0].severity,
            Some(ingest::auto_annotate::FaultSeverity::Warning)
        );
        assert!(warn_faults[0].notes.contains("[WARN] Pack warm (>50C)"));
    }

    #[test]
    fn fault_event_messages_join_on_frame_idx() {
        let mut columns = BTreeMap::new();
        columns.insert(
            "main_module_fault_event.idx".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: false,
                samples: vec![
                    make_sample(10, 1_000, 1.0, 1, Some("SDC1_IMD")),
                    make_sample(11, 2_000, 1.0, 1, Some("SDC1_IMD")),
                    make_sample(12, 3_000, 1.0, 1, Some("SDC1_IMD")),
                    make_sample(13, 4_000, 1.0, 1, Some("SDC1_IMD")),
                    make_sample(14, 5_000, 7.0, 7, None),
                ],
            },
        );
        columns.insert(
            "main_module_fault_event.state".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: false,
                samples: vec![
                    make_sample(10, 1_000, 1.0, 1, None),
                    make_sample(11, 2_000, 1.0, 1, None),
                    make_sample(12, 3_000, 0.0, 0, None),
                    make_sample(13, 4_000, 1.0, 1, None),
                    make_sample(14, 5_000, 1.0, 1, None),
                ],
            },
        );

        let events = ingest::auto_annotate::detect_fault_event_messages(
            &make_partition(columns),
            "2027-04-12",
            200,
        );
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[0].annotation_id,
            "auto_fault_main_module_fault_event.SDC1_IMD_1000"
        );
        assert_eq!(events[0].end_utc_ms, None);
        assert_eq!(
            events[0].severity,
            Some(ingest::auto_annotate::FaultSeverity::Fatal)
        );
        assert_eq!(events[1].start_utc_ms, 4_000);
        assert_eq!(
            events[2].annotation_id,
            "auto_fault_main_module_fault_event.idx_7_5000"
        );
    }

    #[test]
    fn auto_annotate_partition_is_deterministic_and_sorted() {
        let database = test_database();
        let mut columns = BTreeMap::new();
        columns.insert(
            "gps_kinematics.ground_speed".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                is_fault_flag: false,
                samples: vec![
                    make_sample(0, 10_000, 36.0, 360, None),
                    make_sample(1, 20_000, 40.0, 400, None),
                ],
            },
        );
        columns.insert(
            "a_box_fault_sync.PACK_WARM".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: true,
                samples: vec![
                    make_sample(2, 5_000, 0.0, 0, None),
                    make_sample(3, 6_000, 1.0, 1, None),
                    make_sample(4, 8_000, 0.0, 0, None),
                ],
            },
        );
        columns.insert(
            "a_box_fault_event.idx".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: false,
                samples: vec![make_sample(5, 15_000, 2.0, 2, Some("IMD"))],
            },
        );
        columns.insert(
            "a_box_fault_event.state".to_owned(),
            ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: false,
                samples: vec![make_sample(5, 15_000, 1.0, 1, None)],
            },
        );

        let partition = make_partition(columns);
        let first = ingest::auto_annotate::auto_annotate_partition(
            &partition,
            &database,
            "part_abc",
            "2027-04-12",
            999,
        );
        let second = ingest::auto_annotate::auto_annotate_partition(
            &partition,
            &database,
            "part_abc",
            "2027-04-12",
            999,
        );

        assert_eq!(first, second);
        assert_eq!(first.len(), 3);
        assert_eq!(first[0].start_utc_ms, 6_000);
        assert!(first[0].notes.contains("Pack warm (>50C)"));
        assert_eq!(first[1].start_utc_ms, 10_000);
        assert_eq!(
            first[1].category,
            ingest::auto_annotate::CATEGORY_DRIVING_STINT
        );
        assert_eq!(first[2].start_utc_ms, 15_000);
        assert_eq!(first[2].end_utc_ms, None);
    }
}
