use crate::{frame, log_parse, superdbc};
use std::mem;

#[derive(Debug)]
pub struct ParsedMessage {
    pub timestamp: u32,
    pub decoded: superdbc::decode::DecodedMessage,
    pub bus_name: String,
}

#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Copy, Clone)]
// Matches timestamped_frame_t in firmware/common/timestamped_frame/timestamped_frame.h
pub struct TimestampedFrame {
    pub ticks_ms: u32,
    pub identity: u32,
    pub data: [u8; frame::CLASSIC_CAN_MAX_BYTES],
}

impl TimestampedFrame {
    /// Encode a classic CAN frame using the timestamped wire/log format.
    /// Return an error on invalid bus ID (only buses 0-7 are supported).
    pub fn new(
        ticks_ms: u32,
        identity: frame::CanIdentity,
        bus_id: u8,
        data: [u8; frame::CLASSIC_CAN_MAX_BYTES],
    ) -> Result<Self, String> {
        if bus_id > log_parse::consts::MAX_BUS_ID {
            return Err(format!(
                "logging is unavailable for bus {bus_id}; only buses 0-{} are supported",
                log_parse::consts::MAX_BUS_ID
            ));
        }
        Ok(Self {
            ticks_ms,
            identity: identity | ((bus_id as u32) << log_parse::consts::BUS_ID_OFFSET),
            data,
        })
    }

    pub fn bus_id(&self) -> u8 {
        ((self.identity & log_parse::consts::BUS_ID_MASK) >> log_parse::consts::BUS_ID_OFFSET) as u8
    }

    /// Convert log fmt into standard CAN identity (i.e. remove bus ID bits)
    pub fn can_identity(&self) -> frame::CanIdentity {
        self.identity & !log_parse::consts::BUS_ID_MASK
    }
}

/// Decode packed 16-byte [`TimestampedFrame`] records from an in-memory `.log` byte slice.
///
/// Trailing partial frames (when `bytes.len()` is not a multiple of 16 bytes) are skipped
/// with a warning rather than returning an error.
pub fn parse_log_bytes(
    bytes: &[u8],
    source_label: &str,
    database: &superdbc::database::Database,
) -> Vec<ParsedMessage> {
    let frame_size = mem::size_of::<TimestampedFrame>();

    if !bytes.len().is_multiple_of(frame_size) {
        log::warn!(
            "Log {} has length {} which is not a multiple of frame size {}. Skipping trailing partial frame.",
            source_label,
            bytes.len(),
            frame_size
        );
    }

    let chunks = bytes.chunks_exact(frame_size);
    let mut parsed = Vec::with_capacity(chunks.len());

    for raw_chunk in chunks {
        let frame: TimestampedFrame = bytemuck::pod_read_unaligned(raw_chunk);
        let identity = frame.can_identity();
        let bus_id = frame.bus_id();

        let Some(bus) = database.bus_by_id(bus_id) else {
            log::error!("Unknown bus {bus_id} in {source_label}");
            continue;
        };

        if let Ok(decoded) = bus.decode(identity, &frame.data) {
            parsed.push(ParsedMessage {
                timestamp: frame.ticks_ms,
                decoded,
                bus_name: bus.name().to_owned(),
            });
        } else {
            log::error!(
                "Failed to decode message at {} ms with CAN ID {:X} and data {:?} on bus {}",
                frame.ticks_ms,
                identity,
                frame.data,
                bus_id
            );
        }
    }

    parsed
}

pub fn chunk_parsed(parsed: Vec<ParsedMessage>) -> Vec<Vec<ParsedMessage>> {
    let mut chunks = Vec::new();
    let mut current_chunk = Vec::new();
    let mut last_timestamp = None;

    for msg in parsed {
        if let Some(last_ts) = last_timestamp
            && (msg.timestamp < last_ts || msg.timestamp - last_ts > log_parse::consts::MAX_JUMP_MS)
            && !current_chunk.is_empty()
        {
            chunks.push(current_chunk);
            current_chunk = Vec::new();
        }
        last_timestamp = Some(msg.timestamp);
        current_chunk.push(msg);
    }

    if !current_chunk.is_empty() {
        chunks.push(current_chunk);
    }

    // Sort messages within each chunk by timestamp
    for chunk in &mut chunks {
        chunk.sort_by_key(|m| m.timestamp);
    }

    chunks
}
