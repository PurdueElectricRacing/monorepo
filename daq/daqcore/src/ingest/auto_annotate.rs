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
