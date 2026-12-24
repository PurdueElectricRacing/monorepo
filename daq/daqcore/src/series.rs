//! Decoded telemetry time-series and level-of-detail wire DTOs.

pub const OVERVIEW_10HZ_MIN_SPAN_MS: i64 = 60_000;
pub const OVERVIEW_1HZ_MIN_SPAN_MS: i64 = 20 * 60_000;

/// Resolution tier selected for a telemetry query or tile cache entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LodTier {
    /// 1000 ms buckets for wide viewport spans.
    Overview1Hz,
    /// 100 ms buckets for medium viewport spans.
    Overview10Hz,
    /// Native CAN sample rate.
    FullRes,
}

impl LodTier {
    /// Select the default LOD tier for a viewport span in milliseconds.
    pub fn for_span_ms(span_ms: i64) -> Self {
        if span_ms > OVERVIEW_1HZ_MIN_SPAN_MS {
            Self::Overview1Hz
        } else if span_ms >= OVERVIEW_10HZ_MIN_SPAN_MS {
            Self::Overview10Hz
        } else {
            Self::FullRes
        }
    }
}

/// Decoded time-series payload shared across local queries, live buffers, and HTTP tiles.
///
/// Parallel column vectors within each variant are expected to share the same length
/// and be ordered by ascending timestamp.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SignalSeries {
    /// Full-resolution numeric samples sorted by UTC millisecond timestamp.
    Raw { utc_ms: Vec<i64>, values: Vec<f64> },
    /// Pre-aggregated LOD buckets preserving true spike bounds alongside bucket means.
    Envelope {
        bucket_utc_ms: Vec<i64>,
        min: Vec<f64>,
        max: Vec<f64>,
        mean: Vec<f64>,
    },
    /// Run-length encoded enum or fault state intervals.
    Discrete {
        start_utc_ms: Vec<i64>,
        end_utc_ms: Vec<i64>,
        raw_int: Vec<i64>,
        labels: Vec<String>,
    },
}

impl SignalSeries {
    /// Number of samples, buckets, or state intervals in this series.
    pub fn len(&self) -> usize {
        match self {
            Self::Raw { utc_ms, .. } => utc_ms.len(),
            Self::Envelope { bucket_utc_ms, .. } => bucket_utc_ms.len(),
            Self::Discrete { start_utc_ms, .. } => start_utc_ms.len(),
        }
    }

    /// Whether this series contains zero entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether all parallel column vectors in this series have matching lengths.
    pub fn has_valid_columns(&self) -> bool {
        match self {
            Self::Raw { utc_ms, values } => utc_ms.len() == values.len(),
            Self::Envelope {
                bucket_utc_ms,
                min,
                max,
                mean,
            } => {
                let len = bucket_utc_ms.len();
                min.len() == len && max.len() == len && mean.len() == len
            }
            Self::Discrete {
                start_utc_ms,
                end_utc_ms,
                raw_int,
                labels,
            } => {
                let len = start_utc_ms.len();
                end_utc_ms.len() == len && raw_int.len() == len && labels.len() == len
            }
        }
    }

    /// Encode this series into compact binary wire bytes using postcard.
    pub fn to_postcard_bytes(&self) -> Result<Vec<u8>, postcard::Error> {
        postcard::to_allocvec(self)
    }

    /// Decode a series from postcard wire bytes.
    pub fn from_postcard_bytes(bytes: &[u8]) -> Result<Self, postcard::Error> {
        postcard::from_bytes(bytes)
    }
}
