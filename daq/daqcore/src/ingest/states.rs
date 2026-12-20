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

/// Identify fault-flag signals by message and signal naming conventions.
///
/// Event-stream messages (`*_fault_event`) and multiplexed fault tables (`fault_sync_*`)
/// are excluded because they are decoded separately from boolean fault flags.
pub fn is_fault_flag_signal(msg_name: &str, sig_name: &str) -> bool {
    let msg_lower = msg_name.to_ascii_lowercase();
    let sig_lower = sig_name.to_ascii_lowercase();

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

/// Determine whether a signal should be emitted into the RLE state table.
pub fn is_discrete_signal(msg_name: &str, sig_def: &superdbc::message::SignalDefinition) -> bool {
    is_fault_flag_signal(msg_name, sig_def.name())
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

#[cfg(test)]
mod tests {
    use crate::{ingest, superdbc};

    fn sample(
        utc_ms: i64,
        raw_int: i64,
        enum_label: Option<&str>,
    ) -> ingest::decode::DecodedSample {
        ingest::decode::DecodedSample {
            frame_idx: 0,
            utc_ms,
            ticks_ms: 0,
            value: raw_int as f64,
            raw_int,
            enum_label: enum_label.map(str::to_owned),
        }
    }

    #[test]
    fn merges_consecutive_states_and_uses_unknown_fallback() {
        let samples = vec![
            sample(100, 0, Some("IDLE")),
            sample(200, 0, Some("IDLE")),
            sample(300, 1, Some("READY")),
            sample(450, 1, Some("READY")),
            sample(500, 7, None),
            sample(600, 7, None),
        ];

        let intervals = ingest::states::extract_rle_states(&samples);
        assert_eq!(
            intervals,
            vec![
                ingest::states::StateInterval {
                    start_utc_ms: 100,
                    end_utc_ms: 300,
                    raw_int: 0,
                    label: "IDLE".to_owned(),
                },
                ingest::states::StateInterval {
                    start_utc_ms: 300,
                    end_utc_ms: 500,
                    raw_int: 1,
                    label: "READY".to_owned(),
                },
                ingest::states::StateInterval {
                    start_utc_ms: 500,
                    end_utc_ms: 600,
                    raw_int: 7,
                    label: "UNKNOWN_7".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn handles_empty_and_single_sample_inputs() {
        assert!(ingest::states::extract_rle_states(&[]).is_empty());

        let single = vec![sample(1_000, 2, Some("DRIVE"))];
        assert_eq!(
            ingest::states::extract_rle_states(&single),
            vec![ingest::states::StateInterval {
                start_utc_ms: 1_000,
                end_utc_ms: 1_000,
                raw_int: 2,
                label: "DRIVE".to_owned(),
            }]
        );
    }

    #[test]
    fn extracts_only_discrete_and_fault_channels_from_decoded_partition() {
        let json = r#"{
            "content_hash": "0000000000000000000000000000000000000000000000000000000000000000",
            "versions": { "schema_version": "1.2", "hash": "abc1234" },
            "buses": {
                "VCAN": {
                    "bus_id": 0,
                    "baud_rate": 500000,
                    "nodes": [{ "name": "MAIN", "is_external": false }],
                    "messages": [
                        {
                            "id": 300,
                            "is_extended_id": false,
                            "message_name": "main_status",
                            "transmitter": "MAIN",
                            "receivers": [],
                            "length_bytes": 4,
                            "nominal_period_ms": 100,
                            "priority": 2,
                            "description": "",
                            "signals": [
                                {
                                    "signal_name": "pack_voltage",
                                    "description": "",
                                    "data_type": "uint16_t",
                                    "raw_type": "unsigned",
                                    "start_bit": 0,
                                    "bit_length": 16,
                                    "byte_order": "little_endian",
                                    "scale": 0.1,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "V",
                                    "choices": null,
                                    "display_format": null,
                                    "canonical": null
                                },
                                {
                                    "signal_name": "drive_mode",
                                    "description": "",
                                    "data_type": "uint8_t",
                                    "raw_type": "unsigned",
                                    "start_bit": 16,
                                    "bit_length": 8,
                                    "byte_order": "little_endian",
                                    "scale": 1.0,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "",
                                    "choices": { "0": "PARK", "1": "DRIVE" },
                                    "display_format": null,
                                    "canonical": null
                                },
                                {
                                    "signal_name": "imd_fault",
                                    "description": "",
                                    "data_type": "bool",
                                    "raw_type": "unsigned",
                                    "start_bit": 24,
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
        let db = superdbc::database::Database::from_json(json).expect("valid test SuperDBC");
        let clock = ingest::clock::ClockCorrelation {
            clock_slope: 1.0,
            clock_intercept_ms: 1_700_000_000_000.0,
            clock_rms_ms: 0.0,
            confidence: ingest::clock::ClockConfidence::GpsSynced,
            anchor_count: 2,
        };
        let frames = vec![
            ingest::RawFrame::new(0, 300, 0, [100, 0, 0, 0, 0, 0, 0, 0]).unwrap(),
            ingest::RawFrame::new(100, 300, 0, [101, 0, 1, 0, 0, 0, 0, 0]).unwrap(),
            ingest::RawFrame::new(200, 300, 0, [102, 0, 1, 1, 0, 0, 0, 0]).unwrap(),
        ];

        let partition = ingest::decode::decode_frames(&frames, &clock, &db);
        assert!(!partition.columns["main_status.pack_voltage"].is_discrete);
        assert!(partition.columns["main_status.drive_mode"].is_discrete);
        assert!(partition.columns["main_status.imd_fault"].is_discrete);
        assert!(partition.columns["main_status.imd_fault"].is_fault_flag);

        let states = ingest::states::extract_partition_states(&partition);
        let keys: Vec<&str> = states.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec!["main_status.drive_mode", "main_status.imd_fault"]
        );
        assert_eq!(states["main_status.drive_mode"].len(), 2);
        assert_eq!(states["main_status.drive_mode"][0].label, "PARK");
        assert_eq!(states["main_status.drive_mode"][1].label, "DRIVE");
        assert_eq!(states["main_status.imd_fault"].len(), 2);
        assert_eq!(states["main_status.imd_fault"][0].label, "UNKNOWN_0");
        assert_eq!(states["main_status.imd_fault"][1].label, "UNKNOWN_1");
    }
}
