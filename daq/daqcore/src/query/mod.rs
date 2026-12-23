pub mod engine;
pub mod tile;

use crate::series;

pub const OVERVIEW_10HZ_MIN_SPAN_MS: i64 = 60_000;
pub const OVERVIEW_1HZ_MIN_SPAN_MS: i64 = 20 * 60_000;

/// Select the default LOD tier for a viewport span in milliseconds.
pub fn select_lod_tier(span_ms: i64) -> series::LodTier {
    if span_ms > OVERVIEW_1HZ_MIN_SPAN_MS {
        series::LodTier::Overview1Hz
    } else if span_ms >= OVERVIEW_10HZ_MIN_SPAN_MS {
        series::LodTier::Overview10Hz
    } else {
        series::LodTier::FullRes
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SignalRef {
    Raw(String),
    Canonical(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LodSelection {
    Auto,
    Forced(series::LodTier),
}

/// Partition metadata needed to plan and stitch a query without touching storage.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartitionDescriptor {
    pub partition_id: String,
    pub asset_id: String,
    pub superdbc_hash: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryRequest<'a> {
    pub signal: &'a SignalRef,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub lod: LodSelection,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueryResult {
    pub lod: series::LodTier,
    pub series: Option<series::SignalSeries>,
    pub missing_tiles: Vec<tile::TileKey>,
    pub unresolved_partitions: Vec<String>,
}
