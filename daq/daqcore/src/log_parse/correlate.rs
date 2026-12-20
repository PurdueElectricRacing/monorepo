use crate::{ingest, log_parse};
use chrono::Datelike as _;

pub struct CorrelationChunkResult {
    pub parsed_msgs: Vec<log_parse::parse::ParsedMessage>,
    pub correlation_fn: Option<ingest::clock::ClockCorrelation>,
}

pub fn time_correlate_chunks(
    chunks: Vec<Vec<log_parse::parse::ParsedMessage>>,
    reference_year: i32,
) -> Vec<CorrelationChunkResult> {
    chunks
        .into_iter()
        .map(|chunk| time_correlate_chunk(chunk, reference_year))
        .collect()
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

pub fn time_correlate_chunk(
    chunk: Vec<log_parse::parse::ParsedMessage>,
    reference_year: i32,
) -> CorrelationChunkResult {
    let mut gps_samples = Vec::new();

    for msg in &chunk {
        if msg.decoded.name() != "gps_time" {
            continue;
        }
        let Some(utc_ms) = ingest::clock::decode_gps_time_utc_ms(&msg.decoded) else {
            log::error!(
                "GPS message at {} ms has missing or invalid date/time values, skipping",
                msg.timestamp
            );
            continue;
        };
        let Some(dt_utc) = chrono::DateTime::from_timestamp_millis(utc_ms) else {
            continue;
        };
        if dt_utc.year() < reference_year - 2 || dt_utc.year() > reference_year + 2 {
            log::warn!(
                "GPS message at {} ms has suspicious year value {}, skipping",
                msg.timestamp,
                dt_utc.year()
            );
            continue;
        }
        gps_samples.push(ingest::clock::GpsTimeSample {
            ticks_ms: msg.timestamp,
            utc_ms,
        });
    }

    if gps_samples.is_empty() {
        log::warn!("No GPS points found in chunk, cannot correlate timestamps");
        return CorrelationChunkResult::uncorrelated_new(chunk);
    }

    let first_ticks = chunk.first().map(|m| m.timestamp).unwrap_or(0);
    let correlation = ingest::clock::ClockCorrelator::correlate_from_anchors(
        first_ticks,
        &gps_samples,
        &[],
        None,
        0,
    );

    log::info!(
        "GPS correlation successful: slope={:.9}, intercept_ms={:.3}, rms_error_ms={:.2}, points={}",
        correlation.clock_slope,
        correlation.clock_intercept_ms,
        correlation.clock_rms_ms,
        correlation.anchor_count
    );

    CorrelationChunkResult::correlated_new(chunk, correlation)
}
