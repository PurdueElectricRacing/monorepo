use crate::{ingest, superdbc};

#[derive(Debug)]
pub struct ParsedMessage {
    pub timestamp: u32,
    pub decoded: superdbc::decode::DecodedMessage,
    pub bus_name: String,
}

/// Decode packed 16-byte frames from an in-memory `.log` byte slice using the SuperDBC database.
pub fn parse_log_bytes(
    bytes: &[u8],
    source_label: &str,
    database: &superdbc::database::Database,
) -> Vec<ParsedMessage> {
    let raw_frames = ingest::stitcher::parse_raw_frames(bytes, source_label);
    let mut parsed = Vec::with_capacity(raw_frames.len());

    for frame in raw_frames {
        let identity = frame.can_identity();
        let bus_id = frame.bus_id();

        let Some(bus) = database.bus_by_id(bus_id) else {
            log::error!("Unknown bus {bus_id} in {source_label}");
            continue;
        };

        if let Ok(decoded) = bus.decode(identity, &frame.payload) {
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
                frame.payload,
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
            && (msg.timestamp < last_ts || msg.timestamp - last_ts > ingest::MAX_JUMP_MS)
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

    for chunk in &mut chunks {
        chunk.sort_by_key(|m| m.timestamp);
    }

    chunks
}
