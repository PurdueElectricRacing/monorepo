use crate::{annotation, ingest, superdbc};
use std::collections::{BTreeSet, HashMap};

pub fn detect_partition_faults(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();

    for (raw_signal, column) in &partition.columns {
        if !column.is_fault_flag {
            continue;
        }
        let description = database
            .signal_by_raw_name(raw_signal)
            .map(superdbc::message::SignalDefinition::description)
            .unwrap_or("");
        annotations.extend(detect_fault_transitions(
            raw_signal,
            &column.samples,
            day_id,
            updated_at_ms,
            description,
        ));
    }

    annotations.extend(detect_fault_event_messages(
        partition,
        day_id,
        updated_at_ms,
    ));

    annotations
}

fn build_fault_annotation(
    id_key: &str,
    display_label: &str,
    start_utc_ms: i64,
    end_utc_ms: Option<i64>,
    day_id: &str,
    updated_at_ms: i64,
    description: &str,
) -> annotation::Annotation {
    let desc_trimmed = description.trim();
    let notes = if !desc_trimmed.is_empty() && desc_trimmed != display_label {
        format!("{desc_trimmed} - Auto-detected fault transition on {display_label}")
    } else {
        format!("Auto-detected fault transition on {display_label}")
    };

    annotation::Annotation {
        annotation_id: format!("auto_fault_{id_key}_{start_utc_ms}"),
        day_id: day_id.to_owned(),
        start_utc_ms,
        end_utc_ms,
        source: annotation::AnnotationSource::Auto,
        category: annotation::CATEGORY_FAULT.to_owned(),
        // TODO: populate severity from SuperDBC once faultgen exports fault priority
        severity: None,
        label: format!("Fault: {display_label}"),
        notes,
        updated_at_ms,
        deleted: false,
    }
}

fn detect_fault_transitions(
    signal_id: &str,
    samples: &[ingest::decode::DecodedSample],
    day_id: &str,
    updated_at_ms: i64,
    description: &str,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();
    let mut prev_val = 0i64;
    let mut active_start_ms: Option<i64> = None;
    let mut last_ts_ms = 0i64;

    for sample in samples {
        last_ts_ms = sample.utc_ms;
        match (prev_val, active_start_ms) {
            (0, None) if sample.raw_int != 0 => {
                active_start_ms = Some(sample.utc_ms);
            }
            (_, Some(start_ms)) if sample.raw_int == 0 => {
                annotations.push(build_fault_annotation(
                    signal_id,
                    signal_id,
                    start_ms,
                    Some(sample.utc_ms),
                    day_id,
                    updated_at_ms,
                    description,
                ));
                active_start_ms = None;
            }
            _ => {}
        }
        prev_val = sample.raw_int;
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
            description,
        ));
    }

    annotations
}

/// Join `<node>_fault_event.idx` and `.state` on `frame_idx` to emit point annotations on
/// `0 -> non-zero` transitions.
fn detect_fault_event_messages(
    partition: &ingest::decode::DecodedPartition,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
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
                    "",
                ));
            }
        }
    }

    annotations
}
