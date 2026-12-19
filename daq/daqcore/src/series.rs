//! Decoded telemetry time-series and level-of-detail wire DTOs.

/// Resolution tier selected for a telemetry query or tile cache entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LodTier {
    /// 1000 ms buckets for wide viewport spans (roughly > 20 minutes).
    Overview1Hz,
    /// 100 ms buckets for medium viewport spans (roughly 1 to 20 minutes).
    Overview10Hz,
    /// Native CAN sample rate for zoomed views, XY scatter, diagnostics, and exports.
    FullRes,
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
    fn lod_tier_postcard_round_trip() {
        for tier in [
            series::LodTier::Overview1Hz,
            series::LodTier::Overview10Hz,
            series::LodTier::FullRes,
        ] {
            let bytes = postcard::to_allocvec(&tier).expect("serialize LodTier");
            let decoded: series::LodTier =
                postcard::from_bytes(&bytes).expect("deserialize LodTier");
            assert_eq!(decoded, tier);
        }
    }

    #[test]
    fn raw_series_postcard_round_trip() {
        let original = series::SignalSeries::Raw {
            utc_ms: vec![-1_000, 0, 1_700_000_000_000, 1_700_000_000_010],
            values: vec![-12.5, 0.0, 588.4, f64::INFINITY],
        };
        assert_eq!(original.len(), 4);
        assert!(!original.is_empty());

        let bytes = original.to_postcard_bytes().expect("serialize Raw");
        let decoded = series::SignalSeries::from_postcard_bytes(&bytes).expect("deserialize Raw");
        assert_eq!(decoded, original);
    }

    #[test]
    fn raw_series_preserves_nan_through_postcard() {
        let original = series::SignalSeries::Raw {
            utc_ms: vec![10, 20],
            values: vec![f64::NAN, 42.0],
        };
        let bytes = original
            .to_postcard_bytes()
            .expect("serialize Raw with NaN");
        let decoded =
            series::SignalSeries::from_postcard_bytes(&bytes).expect("deserialize Raw with NaN");

        let series::SignalSeries::Raw { utc_ms, values } = decoded else {
            panic!("expected Raw variant");
        };
        assert_eq!(utc_ms, vec![10, 20]);
        assert!(values[0].is_nan());
        assert_eq!(values[1], 42.0);
    }

    #[test]
    fn envelope_series_postcard_round_trip() {
        let original = series::SignalSeries::Envelope {
            bucket_utc_ms: vec![1_700_000_000_000, 1_700_000_000_100],
            min: vec![-5.0, 10.2],
            max: vec![15.0, 25.8],
            mean: vec![4.5, 18.0],
        };
        assert_eq!(original.len(), 2);

        let bytes = original.to_postcard_bytes().expect("serialize Envelope");
        let decoded =
            series::SignalSeries::from_postcard_bytes(&bytes).expect("deserialize Envelope");
        assert_eq!(decoded, original);
    }

    #[test]
    fn discrete_series_postcard_round_trip() {
        let original = series::SignalSeries::Discrete {
            start_utc_ms: vec![1_000, 2_500],
            end_utc_ms: vec![2_500, 5_000],
            raw_int: vec![0, 3],
            labels: vec!["IDLE".to_string(), "READY_TO_DRIVE".to_string()],
        };
        assert_eq!(original.len(), 2);

        let bytes = original.to_postcard_bytes().expect("serialize Discrete");
        let decoded =
            series::SignalSeries::from_postcard_bytes(&bytes).expect("deserialize Discrete");
        assert_eq!(decoded, original);
    }

    #[test]
    fn empty_series_postcard_round_trip() {
        let empty_raw = series::SignalSeries::Raw {
            utc_ms: Vec::new(),
            values: Vec::new(),
        };
        assert!(empty_raw.is_empty());
        assert_eq!(empty_raw.len(), 0);

        let bytes = empty_raw.to_postcard_bytes().expect("serialize empty Raw");
        let decoded =
            series::SignalSeries::from_postcard_bytes(&bytes).expect("deserialize empty Raw");
        assert_eq!(decoded, empty_raw);
    }
}
