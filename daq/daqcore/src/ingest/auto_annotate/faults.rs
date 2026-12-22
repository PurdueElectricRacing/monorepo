use crate::{annotation, ingest, superdbc};

pub fn detect_partition_faults(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();

    for (raw_signal, column) in &partition.columns {
        if !column.is_fault_flag {
            continue;
        }
        let sig_def = database.signal_by_raw_name(raw_signal);
        annotations.extend(detect_fault_transitions(
            raw_signal,
            &column.samples,
            partition_id,
            day_id,
            updated_at_ms,
            sig_def,
        ));
    }

    annotations
}

fn build_fault_annotation(
    signal_id: &str,
    start_utc_ms: i64,
    end_utc_ms: i64,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
    sig_def: Option<&superdbc::message::SignalDefinition>,
) -> annotation::Annotation {
    let description = sig_def
        .map(superdbc::message::SignalDefinition::description)
        .unwrap_or("");
    let severity = sig_def.and_then(superdbc::message::SignalDefinition::fault_priority);
    let desc_trimmed = description.trim();
    let notes = if !desc_trimmed.is_empty() && desc_trimmed != signal_id {
        format!("{desc_trimmed} - Auto-detected fault transition on {signal_id}")
    } else {
        format!("Auto-detected fault transition on {signal_id}")
    };

    annotation::Annotation {
        annotation_id: format!("auto_fault_{partition_id}_{signal_id}_{start_utc_ms}"),
        day_id: day_id.to_owned(),
        start_utc_ms,
        end_utc_ms: Some(end_utc_ms),
        source: annotation::AnnotationSource::Auto,
        category: annotation::CATEGORY_FAULT.to_owned(),
        severity,
        label: format!("Fault: {signal_id}"),
        notes,
        updated_at_ms,
        deleted: false,
    }
}

fn detect_fault_transitions(
    signal_id: &str,
    samples: &[ingest::decode::DecodedSample],
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
    sig_def: Option<&superdbc::message::SignalDefinition>,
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
                    start_ms,
                    sample.utc_ms,
                    partition_id,
                    day_id,
                    updated_at_ms,
                    sig_def,
                ));
                active_start_ms = None;
            }
            _ => {}
        }
        prev_val = sample.raw_int;
    }

    if let Some(start_ms) = active_start_ms {
        annotations.push(build_fault_annotation(
            signal_id,
            start_ms,
            last_ts_ms.max(start_ms),
            partition_id,
            day_id,
            updated_at_ms,
            sig_def,
        ));
    }

    annotations
}
