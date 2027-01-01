use crate::db;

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
    diesel::Queryable,
    diesel::Selectable,
    diesel::Insertable,
    diesel::AsChangeset,
)]
#[diesel(table_name = db::schema::asset_params)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct AssetParam {
    pub asset_id: String,
    pub param_key: String,
    pub value: f64,
    pub unit: String,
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
pub struct TrackDayRow {
    pub day_id: String,
    pub date_iso: String,
    pub title: String,
    pub default_asset_id: Option<String>,
    pub notes: String,
    pub updated_at_ms: i64,
}

impl TrackDayRow {
    pub fn from_core(day: &daqcore::catalog::TrackDay) -> Self {
        Self {
            day_id: day.day_id.clone(),
            date_iso: day.date_iso.clone(),
            title: day.title.clone(),
            default_asset_id: day.default_asset_id.clone(),
            notes: day.notes.clone(),
            updated_at_ms: day.updated_at_ms,
        }
    }

    pub fn into_core(self) -> daqcore::catalog::TrackDay {
        daqcore::catalog::TrackDay {
            day_id: self.day_id,
            date_iso: self.date_iso,
            title: self.title,
            default_asset_id: self.default_asset_id,
            notes: self.notes,
            updated_at_ms: self.updated_at_ms,
        }
    }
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
        daqcore::ingest::clock::ClockConfidence::parse(&self.clock_confidence)
    }

    pub fn into_summary(self) -> Result<daqcore::catalog::PartitionSummary, db::DbError> {
        let clock_confidence = self.parsed_clock_confidence().ok_or_else(|| {
            db::DbError::InvalidData(format!("clock confidence {:?}", self.clock_confidence))
        })?;
        Ok(daqcore::catalog::PartitionSummary {
            day_id: self.day_id,
            descriptor: daqcore::query::PartitionDescriptor {
                partition_id: self.partition_id,
                asset_id: self.asset_id,
                superdbc_hash: self.superdbc_hash,
                start_utc_ms: self.start_utc_ms,
                end_utc_ms: self.end_utc_ms,
            },
            clock_confidence,
        })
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

impl SuperDbcBlob {
    pub fn into_core(self) -> daqcore::catalog::SuperDbcSummary {
        daqcore::catalog::SuperDbcSummary {
            sha256: self.sha256,
            schema_version: self.schema_version,
            created_at_ms: self.created_at_ms,
            byte_size: self.byte_size,
        }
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
#[diesel(table_name = db::schema::derived_signals)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct DerivedSignalRow {
    pub formula_id: String,
    pub display_name: String,
    pub category: String,
    pub expression: String,
    pub unit: String,
    pub description: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

impl DerivedSignalRow {
    pub fn from_core(def: &daqcore::catalog::DerivedSignalDef) -> Self {
        Self {
            formula_id: def.formula_id.clone(),
            display_name: def.display_name.clone(),
            category: def.category.clone(),
            expression: def.expression.clone(),
            unit: def.unit.clone(),
            description: def.description.clone(),
            updated_at_ms: def.updated_at_ms,
            deleted: def.deleted,
        }
    }

    pub fn into_core(self) -> daqcore::catalog::DerivedSignalDef {
        daqcore::catalog::DerivedSignalDef {
            formula_id: self.formula_id,
            display_name: self.display_name,
            category: self.category,
            expression: self.expression,
            unit: self.unit,
            description: self.description,
            updated_at_ms: self.updated_at_ms,
            deleted: self.deleted,
        }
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
pub struct AnnotationRow {
    pub annotation_id: String,
    pub day_id: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: Option<i64>,
    pub source: String,
    pub category: String,
    pub priority: Option<String>,
    pub label: String,
    pub notes: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

impl AnnotationRow {
    pub fn from_core(annotation: &daqcore::annotation::Annotation) -> Self {
        Self {
            annotation_id: annotation.annotation_id.clone(),
            day_id: annotation.day_id.clone(),
            start_utc_ms: annotation.start_utc_ms,
            end_utc_ms: annotation.end_utc_ms,
            source: annotation.source.as_str().to_owned(),
            category: annotation.category.clone(),
            priority: annotation
                .priority
                .map(|priority| priority.as_str().to_owned()),
            label: annotation.label.clone(),
            notes: annotation.notes.clone(),
            updated_at_ms: annotation.updated_at_ms,
            deleted: annotation.deleted,
        }
    }

    pub fn into_core(self) -> Result<daqcore::annotation::Annotation, db::DbError> {
        let source =
            daqcore::annotation::AnnotationSource::parse(&self.source).ok_or_else(|| {
                db::DbError::InvalidData(format!("annotation source {:?}", self.source))
            })?;
        let priority = match self.priority {
            Some(raw) => Some(
                daqcore::superdbc::message::FaultPriority::parse(&raw).ok_or_else(|| {
                    db::DbError::InvalidData(format!("annotation priority {raw:?}"))
                })?,
            ),
            None => None,
        };
        Ok(daqcore::annotation::Annotation {
            annotation_id: self.annotation_id,
            day_id: self.day_id,
            start_utc_ms: self.start_utc_ms,
            end_utc_ms: self.end_utc_ms,
            source,
            category: self.category,
            priority,
            label: self.label,
            notes: self.notes,
            updated_at_ms: self.updated_at_ms,
            deleted: self.deleted,
        })
    }
}
