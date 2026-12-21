use crate::{ingest, superdbc};
use std::collections::BTreeMap;

/// Run-length encoded interval where a discrete enum or fault channel held one raw value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateInterval {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub raw_int: i64,
    pub label: String,
}

/// Match faultlib sync messages (`<node>_fault_sync`), whose signals are per-fault flags.
pub fn is_fault_flag_signal(msg_name: &str) -> bool {
    msg_name.ends_with("_fault_sync")
}

/// Determine whether a signal should be emitted into the RLE state table.
pub fn is_discrete_signal(msg_name: &str, sig_def: &superdbc::message::SignalDefinition) -> bool {
    is_fault_flag_signal(msg_name)
        || sig_def.choices().next().is_some()
        || (sig_def.bit_length() == 1
            && (sig_def.scale() - 1.0).abs() < 1e-9
            && sig_def.offset().abs() < 1e-9)
}

/// Collapse time-sorted samples into contiguous run-length encoded state intervals.
///
/// Adjacent transitions close the outgoing interval at the incoming sample's timestamp
/// so state lanes render without artificial gaps. Unmapped values fall back to `UNKNOWN_<int>`.
pub fn extract_rle_states(samples: &[ingest::decode::DecodedSample]) -> Vec<StateInterval> {
    let mut intervals = Vec::new();
    let Some(first) = samples.first() else {
        return intervals;
    };

    let mut current_start_ms = first.utc_ms;
    let mut last_seen_ms = first.utc_ms;
    let mut current_raw = first.raw_int;
    let mut current_label = resolve_label(first);

    for sample in &samples[1..] {
        if sample.raw_int == current_raw {
            last_seen_ms = sample.utc_ms;
        } else {
            intervals.push(StateInterval {
                start_utc_ms: current_start_ms,
                end_utc_ms: sample.utc_ms,
                raw_int: current_raw,
                label: current_label,
            });
            current_start_ms = sample.utc_ms;
            last_seen_ms = sample.utc_ms;
            current_raw = sample.raw_int;
            current_label = resolve_label(sample);
        }
    }

    intervals.push(StateInterval {
        start_utc_ms: current_start_ms,
        end_utc_ms: last_seen_ms.max(current_start_ms),
        raw_int: current_raw,
        label: current_label,
    });

    intervals
}

/// Extract RLE state intervals for all discrete and fault channels in a decoded partition.
pub fn extract_partition_states(
    partition: &ingest::decode::DecodedPartition,
) -> BTreeMap<String, Vec<StateInterval>> {
    let mut result = BTreeMap::new();
    for (raw_signal, column) in &partition.columns {
        if !column.is_discrete {
            continue;
        }
        let intervals = extract_rle_states(&column.samples);
        if !intervals.is_empty() {
            result.insert(raw_signal.clone(), intervals);
        }
    }
    result
}

fn resolve_label(sample: &ingest::decode::DecodedSample) -> String {
    sample
        .enum_label
        .clone()
        .unwrap_or_else(|| format!("UNKNOWN_{}", sample.raw_int))
}
