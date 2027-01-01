use crate::{annotation, asset, ingest, query};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrackDay {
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
    pub descriptor: query::PartitionDescriptor,
    pub clock_confidence: ingest::clock::ClockConfidence,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SuperDbcSummary {
    pub sha256: String,
    pub schema_version: String,
    pub created_at_ms: i64,
    pub byte_size: i64,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CatalogSnapshot {
    pub days: Vec<TrackDay>,
    pub partitions: Vec<PartitionSummary>,
    pub assets: BTreeMap<String, asset::Asset>,
    pub annotations: Vec<annotation::Annotation>,
    pub superdbcs: Vec<SuperDbcSummary>,
}
