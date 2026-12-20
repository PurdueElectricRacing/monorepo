use crate::ingest;
use std::collections::BTreeMap;

/// Aggregated min/max/mean/count envelope for one fixed-width UTC bucket.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodBucket {
    pub bucket_utc_ms: i64,
    pub min_val: f64,
    pub max_val: f64,
    pub mean_val: f64,
    pub count: u32,
}

/// Aggregate time-sorted decoded samples into lossless fixed-width UTC buckets.
///
/// Non-finite samples are skipped so NaN or infinite telemetry cannot poison bucket bounds.
pub fn bucket_samples(
    samples: &[ingest::decode::DecodedSample],
    bucket_width_ms: i64,
) -> Vec<LodBucket> {
    if samples.is_empty() || bucket_width_ms <= 0 {
        return Vec::new();
    }

    let mut buckets = Vec::new();
    let mut current_bucket_ms: Option<i64> = None;
    let mut min_val = f64::INFINITY;
    let mut max_val = f64::NEG_INFINITY;
    let mut sum_val = 0.0;
    let mut count = 0u32;

    for sample in samples {
        if !sample.value.is_finite() {
            continue;
        }

        let bucket_ms = sample.utc_ms.div_euclid(bucket_width_ms) * bucket_width_ms;
        if let Some(active_bucket) = current_bucket_ms {
            if active_bucket == bucket_ms {
                min_val = min_val.min(sample.value);
                max_val = max_val.max(sample.value);
                sum_val += sample.value;
                count = count.saturating_add(1);
                continue;
            }
            buckets.push(finish_bucket(
                active_bucket,
                min_val,
                max_val,
                sum_val,
                count,
            ));
        }

        current_bucket_ms = Some(bucket_ms);
        min_val = sample.value;
        max_val = sample.value;
        sum_val = sample.value;
        count = 1;
    }

    if let Some(active_bucket) = current_bucket_ms
        && count > 0
    {
        buckets.push(finish_bucket(
            active_bucket,
            min_val,
            max_val,
            sum_val,
            count,
        ));
    }

    buckets
}

/// Aggregate time-sorted decoded samples into 100 ms (10 Hz) overview buckets.
pub fn bucket_10hz(samples: &[ingest::decode::DecodedSample]) -> Vec<LodBucket> {
    bucket_samples(samples, ingest::BUCKET_10HZ_MS)
}

/// Aggregate time-sorted decoded samples into 1000 ms (1 Hz) overview buckets.
pub fn bucket_1hz(samples: &[ingest::decode::DecodedSample]) -> Vec<LodBucket> {
    bucket_samples(samples, ingest::BUCKET_1HZ_MS)
}

/// Aggregate every signal column in a decoded partition into `(raw_signal, bucket_utc_ms)` order.
pub fn bucket_partition(
    partition: &ingest::decode::DecodedPartition,
    bucket_width_ms: i64,
) -> BTreeMap<String, Vec<LodBucket>> {
    let mut result = BTreeMap::new();
    for (raw_signal, column) in &partition.columns {
        let buckets = bucket_samples(&column.samples, bucket_width_ms);
        if !buckets.is_empty() {
            result.insert(raw_signal.clone(), buckets);
        }
    }
    result
}

fn finish_bucket(
    bucket_utc_ms: i64,
    min_val: f64,
    max_val: f64,
    sum_val: f64,
    count: u32,
) -> LodBucket {
    // Clamp guards against 1-ULP floating-point drift outside [min_val, max_val].
    let mean_val = (sum_val / f64::from(count)).clamp(min_val, max_val);
    LodBucket {
        bucket_utc_ms,
        min_val,
        max_val,
        mean_val,
        count,
    }
}
