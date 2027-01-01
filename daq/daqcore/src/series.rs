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
    /// Run-length encoded enum and fault state intervals.
    Discrete,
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

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview1Hz => "1hz",
            Self::Overview10Hz => "10hz",
            Self::FullRes => "full_res",
            Self::Discrete => "discrete",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "1hz" => Some(Self::Overview1Hz),
            "10hz" => Some(Self::Overview10Hz),
            "full_res" => Some(Self::FullRes),
            "discrete" => Some(Self::Discrete),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RawSample {
    pub utc_ms: i64,
    pub value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EnvelopeBucket {
    pub bucket_utc_ms: i64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiscreteInterval {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub raw_int: i64,
    pub label: String,
}

/// Decoded time-series payload shared across local queries, live buffers, and HTTP tiles.
///
/// Entries within each variant are expected to be ordered by ascending timestamp.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SignalSeries {
    /// Full-resolution numeric samples sorted by UTC millisecond timestamp.
    Raw(Vec<RawSample>),
    /// Pre-aggregated LOD buckets preserving true spike bounds alongside bucket means.
    Envelope(Vec<EnvelopeBucket>),
    /// Run-length encoded enum or fault state intervals.
    Discrete(Vec<DiscreteInterval>),
}

impl SignalSeries {
    /// Number of samples, buckets, or state intervals in this series.
    pub fn len(&self) -> usize {
        match self {
            Self::Raw(samples) => samples.len(),
            Self::Envelope(buckets) => buckets.len(),
            Self::Discrete(intervals) => intervals.len(),
        }
    }

    /// Whether this series contains zero entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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

#[cfg(test)]
mod tests {
    use crate::series;

    #[test]
    fn lod_tier_str_round_trip() {
        for tier in [
            series::LodTier::Overview1Hz,
            series::LodTier::Overview10Hz,
            series::LodTier::FullRes,
            series::LodTier::Discrete,
        ] {
            assert_eq!(series::LodTier::parse(tier.as_str()), Some(tier));
        }
        assert_eq!(series::LodTier::parse(""), None);
        assert_eq!(series::LodTier::parse("fullres"), None);
    }
}
