use crate::db;

pub const CLOCK_CONFIDENCE_GPS_SYNCED: &str = "GpsSynced";
pub const CLOCK_CONFIDENCE_MANUAL: &str = "Manual";

pub fn clock_confidence_as_str(
    confidence: daqcore::ingest::clock::ClockConfidence,
) -> &'static str {
    match confidence {
        daqcore::ingest::clock::ClockConfidence::GpsSynced => CLOCK_CONFIDENCE_GPS_SYNCED,
        daqcore::ingest::clock::ClockConfidence::Manual => CLOCK_CONFIDENCE_MANUAL,
    }
}

pub fn clock_confidence_from_str(value: &str) -> Option<daqcore::ingest::clock::ClockConfidence> {
    match value {
        CLOCK_CONFIDENCE_GPS_SYNCED => Some(daqcore::ingest::clock::ClockConfidence::GpsSynced),
        CLOCK_CONFIDENCE_MANUAL => Some(daqcore::ingest::clock::ClockConfidence::Manual),
        _ => None,
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::assets)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Asset {
    pub asset_id: String,
    pub name: String,
    pub description: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::track_days)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
#[diesel(treat_none_as_null = true)]
pub struct TrackDay {
    pub day_id: String,
    pub date_iso: String,
    pub title: String,
    pub default_asset_id: Option<String>,
    pub notes: String,
    pub updated_at_ms: i64,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::partitions)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Partition {
    pub partition_id: String,
    pub day_id: String,
    pub asset_id: String,
    pub superdbc_hash: String,
    pub boot_epoch: i64,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub clock_slope: f64,
    pub clock_intercept_ms: f64,
    pub clock_confidence: String,
    pub clock_rms_ms: f64,
}

impl Partition {
    pub fn parsed_clock_confidence(&self) -> Option<daqcore::ingest::clock::ClockConfidence> {
        clock_confidence_from_str(&self.clock_confidence)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::superdbc_blobs)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SuperDbcBlob {
    pub sha256: String,
    pub schema_version: String,
    pub created_at_ms: i64,
    pub byte_size: i64,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::raw_assets)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct RawAsset {
    pub raw_hash: String,
    pub partition_id: String,
    pub filename: String,
    pub kind: String,
    pub byte_size: i64,
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::annotations)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
#[diesel(treat_none_as_null = true)]
pub(crate) struct AnnotationRow {
    pub annotation_id: String,
    pub day_id: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: Option<i64>,
    pub source: String,
    pub category: String,
    pub severity: Option<String>,
    pub label: String,
    pub notes: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

impl AnnotationRow {
    pub(crate) fn from_core(annotation: &daqcore::annotation::Annotation) -> Self {
        Self {
            annotation_id: annotation.annotation_id.clone(),
            day_id: annotation.day_id.clone(),
            start_utc_ms: annotation.start_utc_ms,
            end_utc_ms: annotation.end_utc_ms,
            source: annotation.source.as_str().to_owned(),
            category: annotation.category.clone(),
            severity: annotation
                .severity
                .map(|priority| priority.as_str().to_owned()),
            label: annotation.label.clone(),
            notes: annotation.notes.clone(),
            updated_at_ms: annotation.updated_at_ms,
            deleted: annotation.deleted,
        }
    }

    pub(crate) fn into_core(self) -> Result<daqcore::annotation::Annotation, db::DbError> {
        let source =
            daqcore::annotation::AnnotationSource::parse(&self.source).ok_or_else(|| {
                db::DbError::InvalidData(format!("annotation source {:?}", self.source))
            })?;
        let severity =
            match self.severity {
                Some(raw) => Some(parse_fault_priority(&raw).ok_or_else(|| {
                    db::DbError::InvalidData(format!("annotation severity {raw:?}"))
                })?),
                None => None,
            };
        Ok(daqcore::annotation::Annotation {
            annotation_id: self.annotation_id,
            day_id: self.day_id,
            start_utc_ms: self.start_utc_ms,
            end_utc_ms: self.end_utc_ms,
            source,
            category: self.category,
            severity,
            label: self.label,
            notes: self.notes,
            updated_at_ms: self.updated_at_ms,
            deleted: self.deleted,
        })
    }
}

fn parse_fault_priority(value: &str) -> Option<daqcore::superdbc::message::FaultPriority> {
    match value {
        "warning" => Some(daqcore::superdbc::message::FaultPriority::Warning),
        "error" => Some(daqcore::superdbc::message::FaultPriority::Error),
        "fatal" => Some(daqcore::superdbc::message::FaultPriority::Fatal),
        _ => None,
    }
}
