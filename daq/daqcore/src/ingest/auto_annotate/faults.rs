use crate::{annotation, ingest, superdbc};

struct FaultSignal<'a> {
    id: &'a str,
    priority: superdbc::message::FaultPriority,
    description: &'a str,
}

pub fn detect_partition_faults(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations = Vec::new();

    for (raw_signal, column) in &partition.columns {
        let Some(sig_def) = database.signal_by_raw_name(raw_signal) else {
            continue;
        };
        let Some(priority) = sig_def.fault_priority() else {
            continue;
        };
        let fault = FaultSignal {
            id: raw_signal,
            priority,
            description: sig_def.description(),
        };
        annotations.extend(detect_fault_transitions(
            &fault,
            &column.samples,
            partition_id,
            day_id,
            updated_at_ms,
        ));
    }

    annotations
}

fn build_fault_annotation(
    fault: &FaultSignal<'_>,
    start_utc_ms: i64,
    end_utc_ms: i64,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> annotation::Annotation {
    let desc_trimmed = fault.description.trim();
    let notes = if !desc_trimmed.is_empty() && desc_trimmed != fault.id {
        format!(
            "{desc_trimmed} - Auto-detected fault transition on {}",
            fault.id
        )
    } else {
        format!("Auto-detected fault transition on {}", fault.id)
    };

    annotation::Annotation {
        annotation_id: format!("auto_fault_{partition_id}_{}_{start_utc_ms}", fault.id),
        day_id: day_id.to_owned(),
        start_utc_ms,
        end_utc_ms: Some(end_utc_ms),
        source: annotation::AnnotationSource::Auto,
        category: annotation::CATEGORY_FAULT.to_owned(),
        priority: Some(fault.priority),
        label: format!("Fault: {}", fault.id),
        notes,
        updated_at_ms,
        deleted: false,
    }
}

fn detect_fault_transitions(
    fault: &FaultSignal<'_>,
    samples: &[ingest::decode::DecodedSample],
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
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
                    fault,
                    start_ms,
                    sample.utc_ms,
                    partition_id,
                    day_id,
                    updated_at_ms,
                ));
                active_start_ms = None;
            }
            _ => {}
        }
        prev_val = sample.raw_int;
    }

    if let Some(start_ms) = active_start_ms {
        annotations.push(build_fault_annotation(
            fault,
            start_ms,
            last_ts_ms.max(start_ms),
            partition_id,
            day_id,
            updated_at_ms,
        ));
    }

    annotations
}
