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
/// Signals decoded from the same CAN frame share an identical `frame_idx`.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSample {
    pub frame_idx: u32,
    pub utc_ms: i64,
    pub ticks_ms: u32,
    pub value: f64,
    pub raw_int: i64,
    pub enum_label: Option<String>,
}

/// Decoded samples for one `msg.sig`, sorted by `(utc_ms, frame_idx)`.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSignalColumn {
    pub is_discrete: bool,
    pub is_fault_flag: bool,
    pub samples: Vec<DecodedSample>,
}

/// Counts of raw frames skipped during partition decoding, grouped by failure cause.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DecodeSkipCounts {
    pub unknown_bus: u32,
    pub unknown_message: u32,
    pub invalid_payload_length: u32,
}

impl DecodeSkipCounts {
    pub fn total(&self) -> u32 {
        self.unknown_bus
            .saturating_add(self.unknown_message)
            .saturating_add(self.invalid_payload_length)
    }
}

/// In-RAM decoded partition keyed by `msg.sig` names in lexicographical order.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedPartition {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub frame_count: u32,
    pub skipped_frames: DecodeSkipCounts,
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

    let max_span_u64 = max_span_ms as u64;
    let mut windows = Vec::new();
    let mut current_frames = Vec::new();
    let mut window_start_utc_ms: Option<i64> = None;

    for &stitched in &epoch.frames {
        let utc_ms = clock.ticks_to_utc_ms(stitched.frame.ticks_ms);
        let anchor_start = *window_start_utc_ms.get_or_insert(utc_ms);

        if utc_ms.abs_diff(anchor_start) >= max_span_u64 && !current_frames.is_empty() {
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
/// Undecodable frames are counted in `skipped_frames` and summarized with a single warning per window.
pub fn decode_window(
    window: &PartitionWindow,
    database: &superdbc::database::Database,
) -> DecodedPartition {
    let mut columns: BTreeMap<String, DecodedSignalColumn> = BTreeMap::new();
    let mut next_frame_idx = 0u32;
    let mut skipped_frames = DecodeSkipCounts::default();

    for timed in &window.frames {
        let frame = timed.stitched.frame;
        let decoded = match database.decode(frame.bus_id(), frame.can_identity(), &frame.payload) {
            Ok(decoded) => decoded,
            Err(superdbc::error::DecodeError::UnknownBus { .. }) => {
                skipped_frames.unknown_bus = skipped_frames.unknown_bus.saturating_add(1);
                continue;
            }
            Err(superdbc::error::DecodeError::UnknownMessage { .. }) => {
                skipped_frames.unknown_message = skipped_frames.unknown_message.saturating_add(1);
                continue;
            }
            Err(superdbc::error::DecodeError::InvalidPayloadLength { .. }) => {
                skipped_frames.invalid_payload_length =
                    skipped_frames.invalid_payload_length.saturating_add(1);
                continue;
            }
        };

        let frame_idx = next_frame_idx;
        next_frame_idx = next_frame_idx.saturating_add(1);
        let msg_name = decoded.name();
        let msg_def = database.message_by_key(decoded.key());

        for (sig_name, sig_value) in decoded.iter() {
            let raw_signal = format!("{msg_name}.{sig_name}");
            let column = columns.entry(raw_signal).or_insert_with(|| {
                let is_fault_flag = ingest::states::is_fault_flag_signal(msg_name);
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

    let total_skipped = skipped_frames.total();
    if total_skipped > 0 {
        log::warn!(
            "Partition window [{}..{}] skipped {total_skipped} frames (unknown_bus={}, unknown_message={}, invalid_payload_length={})",
            window.start_utc_ms,
            window.end_utc_ms,
            skipped_frames.unknown_bus,
            skipped_frames.unknown_message,
            skipped_frames.invalid_payload_length,
        );
    }

    DecodedPartition {
        start_utc_ms: window.start_utc_ms,
        end_utc_ms: window.end_utc_ms,
        frame_count: next_frame_idx,
        skipped_frames,
        source_file_indices: window.source_file_indices.clone(),
        columns,
    }
}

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
