use crate::{ingest, superdbc};
use std::collections::{BTreeMap, BTreeSet};

/// A stitched raw CAN frame paired with its correlated UTC millisecond timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedFrame {
    pub utc_ms: i64,
    pub stitched: ingest::StitchedFrame,
}

/// Contiguous slice of correlated frames bounded to at most one partition window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionWindow {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub source_file_indices: Vec<usize>,
    pub frames: Vec<TimedFrame>,
}

/// Single decoded signal observation carrying its originating CAN frame index.
///
/// Signals decoded from the same CAN frame share an identical `frame_idx`,
/// keeping multi-signal messages 1:1 co-aligned even when frames share a millisecond.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSample {
    pub frame_idx: u32,
    pub utc_ms: i64,
    pub ticks_ms: u32,
    pub value: f64,
    pub raw_int: i64,
    pub enum_label: Option<String>,
}

/// Decoded samples for one bus-agnostic `msg.sig` channel, sorted by `(utc_ms, frame_idx)`.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSignalColumn {
    pub is_discrete: bool,
    pub is_fault_flag: bool,
    pub samples: Vec<DecodedSample>,
}

/// In-RAM decoded partition keyed by bus-agnostic `msg.sig` names in lexicographical order.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedPartition {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub frame_count: u32,
    pub source_file_indices: Vec<usize>,
    pub columns: BTreeMap<String, DecodedSignalColumn>,
}

/// Slice a correlated boot epoch into contiguous partition windows of at most `max_span_ms`.
pub fn slice_epoch_windows(
    epoch: &ingest::BootEpoch,
    clock: &ingest::clock::ClockCorrelation,
    max_span_ms: i64,
) -> Vec<PartitionWindow> {
    if epoch.frames.is_empty() || max_span_ms <= 0 {
        return Vec::new();
    }

    let mut windows = Vec::new();
    let mut current_frames = Vec::new();
    let mut window_start_utc_ms: Option<i64> = None;

    for &stitched in &epoch.frames {
        let utc_ms = clock.ticks_to_utc_ms(stitched.frame.ticks_ms);
        let anchor_start = *window_start_utc_ms.get_or_insert(utc_ms);

        if utc_ms.saturating_sub(anchor_start) >= max_span_ms && !current_frames.is_empty() {
            windows.push(build_window(current_frames));
            current_frames = Vec::new();
            window_start_utc_ms = Some(utc_ms);
        }

        current_frames.push(TimedFrame { utc_ms, stitched });
    }

    if !current_frames.is_empty() {
        windows.push(build_window(current_frames));
    }

    windows
}

/// Decode a single partition window via SuperDBC into `(raw_signal, utc_ms, frame_idx)` order.
///
/// Frames whose bus ID, CAN identity, or payload length do not match the database are skipped.
pub fn decode_window(
    window: &PartitionWindow,
    database: &superdbc::database::Database,
) -> DecodedPartition {
    let mut columns: BTreeMap<String, DecodedSignalColumn> = BTreeMap::new();
    let mut next_frame_idx = 0u32;

    for timed in &window.frames {
        let frame = timed.stitched.frame;
        let Ok(decoded) = database.decode(frame.bus_id(), frame.can_identity(), &frame.payload)
        else {
            continue;
        };

        let frame_idx = next_frame_idx;
        next_frame_idx = next_frame_idx.saturating_add(1);
        let msg_name = decoded.name();
        let msg_def = database.message_by_key(decoded.key());

        for (sig_name, sig_value) in decoded.iter() {
            let raw_signal = format!("{msg_name}.{sig_name}");
            let column = columns.entry(raw_signal).or_insert_with(|| {
                let is_fault_flag = ingest::states::is_fault_flag_signal(msg_name, sig_name);
                let is_discrete = is_fault_flag
                    || sig_value.enum_label().is_some()
                    || msg_def
                        .and_then(|msg| msg.signal(sig_name))
                        .is_some_and(|sig| ingest::states::is_discrete_signal(msg_name, sig));
                DecodedSignalColumn {
                    is_discrete,
                    is_fault_flag,
                    samples: Vec::new(),
                }
            });

            let raw_int = sig_value
                .int_rounded()
                .clamp(i64::MIN as i128, i64::MAX as i128) as i64;

            column.samples.push(DecodedSample {
                frame_idx,
                utc_ms: timed.utc_ms,
                ticks_ms: frame.ticks_ms,
                value: sig_value.physical(),
                raw_int,
                enum_label: sig_value.enum_label().map(str::to_owned),
            });
        }
    }

    for column in columns.values_mut() {
        column
            .samples
            .sort_by_key(|sample| (sample.utc_ms, sample.frame_idx));
    }

    DecodedPartition {
        start_utc_ms: window.start_utc_ms,
        end_utc_ms: window.end_utc_ms,
        frame_count: next_frame_idx,
        source_file_indices: window.source_file_indices.clone(),
        columns,
    }
}

/// Slice a correlated boot epoch into `<= 15 min` windows and decode each partition.
pub fn decode_boot_epoch(
    epoch: &ingest::BootEpoch,
    clock: &ingest::clock::ClockCorrelation,
    database: &superdbc::database::Database,
) -> Vec<DecodedPartition> {
    slice_epoch_windows(epoch, clock, ingest::MAX_PARTITION_SPAN_MS)
        .iter()
        .map(|window| decode_window(window, database))
        .collect()
}

/// Decode a flat slice of raw frames as one partition window.
pub fn decode_frames(
    frames: &[ingest::RawFrame],
    clock: &ingest::clock::ClockCorrelation,
    database: &superdbc::database::Database,
) -> DecodedPartition {
    if frames.is_empty() {
        return DecodedPartition {
            start_utc_ms: 0,
            end_utc_ms: 0,
            frame_count: 0,
            source_file_indices: Vec::new(),
            columns: BTreeMap::new(),
        };
    }

    let timed_frames: Vec<TimedFrame> = frames
        .iter()
        .copied()
        .map(|frame| TimedFrame {
            utc_ms: clock.ticks_to_utc_ms(frame.ticks_ms),
            stitched: ingest::StitchedFrame {
                frame,
                source_file_idx: 0,
            },
        })
        .collect();

    let window = build_window(timed_frames);
    decode_window(&window, database)
}

fn build_window(frames: Vec<TimedFrame>) -> PartitionWindow {
    let mut start_utc_ms = i64::MAX;
    let mut end_utc_ms = i64::MIN;
    let mut file_indices = BTreeSet::new();

    for frame in &frames {
        start_utc_ms = start_utc_ms.min(frame.utc_ms);
        end_utc_ms = end_utc_ms.max(frame.utc_ms);
        file_indices.insert(frame.stitched.source_file_idx);
    }

    PartitionWindow {
        start_utc_ms,
        end_utc_ms,
        source_file_indices: file_indices.into_iter().collect(),
        frames,
    }
}

#[cfg(test)]
mod tests {
    use crate::{ingest, superdbc};

    fn test_database() -> superdbc::database::Database {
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
                            "id": 256,
                            "is_extended_id": false,
                            "message_name": "main_diag_name",
                            "transmitter": "MAIN",
                            "receivers": [],
                            "length_bytes": 3,
                            "nominal_period_ms": 100,
                            "priority": 3,
                            "description": "",
                            "signals": [
                                {
                                    "signal_name": "task_id",
                                    "description": "",
                                    "data_type": "uint8_t",
                                    "raw_type": "unsigned",
                                    "start_bit": 0,
                                    "bit_length": 8,
                                    "byte_order": "little_endian",
                                    "scale": 1.0,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "",
                                    "choices": null,
                                    "display_format": null,
                                    "canonical": null
                                },
                                {
                                    "signal_name": "char_index",
                                    "description": "",
                                    "data_type": "uint8_t",
                                    "raw_type": "unsigned",
                                    "start_bit": 8,
                                    "bit_length": 8,
                                    "byte_order": "little_endian",
                                    "scale": 1.0,
                                    "offset": 0.0,
                                    "limits": null,
                                    "unit": "",
                                    "choices": null,
                                    "display_format": null,
                                    "canonical": null
                                },
                                {
                                    "signal_name": "character",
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
                                    "choices": null,
                                    "display_format": null,
                                    "canonical": null
                                }
                            ]
                        }
                    ]
                },
                "MCAN": {
                    "bus_id": 1,
                    "baud_rate": 500000,
                    "nodes": [{ "name": "A_BOX", "is_external": false }],
                    "messages": [
                        {
                            "id": 512,
                            "is_extended_id": false,
                            "message_name": "pack_status",
                            "transmitter": "A_BOX",
                            "receivers": [],
                            "length_bytes": 3,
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
                                    "display_format": "1f",
                                    "canonical": null
                                },
                                {
                                    "signal_name": "state",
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
                                    "choices": { "0": "IDLE", "1": "READY" },
                                    "display_format": null,
                                    "canonical": null
                                }
                            ]
                        }
                    ]
                }
            }
        }"#;
        superdbc::database::Database::from_json(json).expect("valid test SuperDBC")
    }

    fn unit_clock(base_utc_ms: i64) -> ingest::clock::ClockCorrelation {
        ingest::clock::ClockCorrelation {
            clock_slope: 1.0,
            clock_intercept_ms: base_utc_ms as f64,
            clock_rms_ms: 0.0,
            confidence: ingest::clock::ClockConfidence::GpsSynced,
            anchor_count: 2,
        }
    }

    #[test]
    fn frame_idx_preserves_one_to_one_coalignment_on_shared_timestamps() {
        let db = test_database();
        let clock = unit_clock(1_700_000_000_000);

        // Two multi-signal frames share ticks_ms = 500; frame_idx must keep their fields paired.
        let frames = vec![
            ingest::RawFrame::new(500, 256, 0, [1, 0, b'T', 0, 0, 0, 0, 0]).unwrap(),
            ingest::RawFrame::new(500, 256, 0, [1, 1, b'X', 0, 0, 0, 0, 0]).unwrap(),
            ingest::RawFrame::new(510, 512, 1, [0xE8, 0x03, 1, 0, 0, 0, 0, 0]).unwrap(),
            ingest::RawFrame::new(520, 256, 0, [2, 0, b'R', 0, 0, 0, 0, 0]).unwrap(),
        ];

        let partition = ingest::decode::decode_frames(&frames, &clock, &db);
        assert_eq!(partition.frame_count, 4);

        // Keys are bus-agnostic "msg.sig" in lexicographical order.
        let keys: Vec<&str> = partition.columns.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![
                "main_diag_name.char_index",
                "main_diag_name.character",
                "main_diag_name.task_id",
                "pack_status.pack_voltage",
                "pack_status.state",
            ]
        );

        let task_ids = &partition.columns["main_diag_name.task_id"].samples;
        let char_indices = &partition.columns["main_diag_name.char_index"].samples;
        let chars = &partition.columns["main_diag_name.character"].samples;
        assert_eq!(task_ids.len(), 3);
        assert_eq!(char_indices.len(), 3);
        assert_eq!(chars.len(), 3);

        for i in 0..3 {
            assert_eq!(task_ids[i].frame_idx, char_indices[i].frame_idx);
            assert_eq!(task_ids[i].frame_idx, chars[i].frame_idx);
            assert_eq!(task_ids[i].utc_ms, char_indices[i].utc_ms);
            assert_eq!(task_ids[i].utc_ms, chars[i].utc_ms);
        }
        assert_eq!(
            task_ids.iter().map(|s| s.frame_idx).collect::<Vec<_>>(),
            vec![0, 1, 3]
        );
        assert_eq!(
            chars.iter().map(|s| s.raw_int as u8).collect::<Vec<_>>(),
            vec![b'T', b'X', b'R']
        );

        let voltage = &partition.columns["pack_status.pack_voltage"].samples[0];
        assert_eq!(voltage.frame_idx, 2);
        assert!((voltage.value - 100.0).abs() < 1e-9);

        let state = &partition.columns["pack_status.state"].samples[0];
        assert_eq!(state.frame_idx, 2);
        assert_eq!(state.raw_int, 1);
        assert_eq!(state.enum_label.as_deref(), Some("READY"));
    }

    #[test]
    fn boot_epoch_splits_at_fifteen_minutes_and_skips_unknown_frames() {
        let db = test_database();
        let clock = unit_clock(1_700_000_000_000);

        let epoch = ingest::BootEpoch {
            boot_epoch: 0,
            frames: vec![
                ingest::StitchedFrame {
                    frame: ingest::RawFrame::new(0, 512, 1, [10, 0, 0, 0, 0, 0, 0, 0]).unwrap(),
                    source_file_idx: 0,
                },
                ingest::StitchedFrame {
                    frame: ingest::RawFrame::new(60_000, 0x7FF, 0, [0; 8]).unwrap(),
                    source_file_idx: 0,
                },
                ingest::StitchedFrame {
                    frame: ingest::RawFrame::new(899_999, 512, 1, [20, 0, 1, 0, 0, 0, 0, 0])
                        .unwrap(),
                    source_file_idx: 1,
                },
                ingest::StitchedFrame {
                    frame: ingest::RawFrame::new(900_000, 512, 1, [30, 0, 1, 0, 0, 0, 0, 0])
                        .unwrap(),
                    source_file_idx: 2,
                },
            ],
            source_file_indices: vec![0, 1, 2],
        };

        let partitions = ingest::decode::decode_boot_epoch(&epoch, &clock, &db);
        assert_eq!(partitions.len(), 2);

        assert_eq!(partitions[0].frame_count, 2);
        assert_eq!(partitions[0].source_file_indices, vec![0, 1]);
        assert_eq!(
            partitions[0].end_utc_ms - partitions[0].start_utc_ms,
            899_999
        );

        assert_eq!(partitions[1].frame_count, 1);
        assert_eq!(partitions[1].source_file_indices, vec![2]);
        assert_eq!(
            partitions[1].columns["pack_status.pack_voltage"].samples[0].frame_idx,
            0
        );
    }
}
