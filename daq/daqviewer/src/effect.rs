use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CatalogSource {
    Local,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrackDaySummary {
    pub day_id: String,
    pub date_iso: String,
    pub title: String,
    pub default_asset_id: Option<String>,
    pub notes: String,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartitionSummary {
    pub day_id: String,
    pub descriptor: daqcore::query::PartitionDescriptor,
    pub clock_confidence: daqcore::ingest::clock::ClockConfidence,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CatalogSnapshot {
    pub days: Vec<TrackDaySummary>,
    pub partitions: Vec<PartitionSummary>,
    pub assets: BTreeMap<String, daqcore::asset::Asset>,
    pub annotations: Vec<daqcore::annotation::Annotation>,
}

/// Declarative side effects drained once per frame by the desktop or web host.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    FetchTile(daqcore::query::tile::TileKey),
}

/// Asynchronous completions delivered by the host.
#[derive(Debug)]
pub enum HostEvent {
    TileLoaded {
        key: daqcore::query::tile::TileKey,
        series: daqcore::series::SignalSeries,
    },
    TileFailed {
        key: daqcore::query::tile::TileKey,
        error: String,
    },
    CatalogLoaded {
        source: CatalogSource,
        snapshot: CatalogSnapshot,
    },
    SuperDbcLoaded {
        sha256: String,
        database: Box<daqcore::superdbc::database::Database>,
    },
}
