pub mod engine;
pub mod tile;

use crate::series;

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SignalRef {
    Raw(String),
    Canonical(String),
}

impl SignalRef {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Raw(name) | Self::Canonical(name) => name.as_str(),
        }
    }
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
