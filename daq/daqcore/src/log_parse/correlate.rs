use crate::{ingest, log_parse};

pub struct CorrelationChunkResult {
    pub parsed_msgs: Vec<log_parse::parse::ParsedMessage>,
    pub correlation_fn: Option<ingest::clock::ClockCorrelation>,
}

pub fn time_correlate_chunks(
    chunks: Vec<Vec<log_parse::parse::ParsedMessage>>,
) -> Vec<CorrelationChunkResult> {
    chunks.into_iter().map(time_correlate_chunk).collect()
}

impl CorrelationChunkResult {
    pub fn uncorrelated_new(chunk: Vec<log_parse::parse::ParsedMessage>) -> Self {
        Self {
            parsed_msgs: chunk,
            correlation_fn: None,
        }
    }

    pub fn correlated_new(
        chunk: Vec<log_parse::parse::ParsedMessage>,
        correlation_fn: ingest::clock::ClockCorrelation,
    ) -> Self {
        Self {
            parsed_msgs: chunk,
            correlation_fn: Some(correlation_fn),
        }
    }
}

pub fn time_correlate_chunk(chunk: Vec<log_parse::parse::ParsedMessage>) -> CorrelationChunkResult {
    let mut gps_samples = Vec::new();

    for msg in &chunk {
        if msg.decoded.name() != "gps_time" {
            continue;
        }
        let Some(utc_ms) = ingest::clock::decode_gps_time_utc_ms(&msg.decoded) else {
            log::warn!(
                "GPS message at {} ms has missing, invalid, or out-of-range date/time values, skipping",
                msg.timestamp
            );
            continue;
        };
        gps_samples.push(ingest::clock::GpsTimeSample {
            ticks_ms: msg.timestamp,
            utc_ms,
        });
    }

    let Some(correlation) = ingest::clock::ClockCorrelator::correlate_gps(&gps_samples) else {
        log::warn!(
            "GPS correlation failed for chunk ({} usable GPS samples), cannot correlate timestamps",
            gps_samples.len()
        );
        return CorrelationChunkResult::uncorrelated_new(chunk);
    };

    log::info!(
        "GPS correlation successful: slope={:.9}, intercept_ms={:.3}, rms_error_ms={:.2}, points={}",
        correlation.clock_slope,
        correlation.clock_intercept_ms,
        correlation.clock_rms_ms,
        correlation.anchor_count
    );

    CorrelationChunkResult::correlated_new(chunk, correlation)
}
