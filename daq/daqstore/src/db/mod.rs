pub mod models;
pub mod schema;

use crate::db;
use diesel::{
    ExpressionMethods as _, OptionalExtension as _, QueryDsl as _, RunQueryDsl as _,
    SelectableHelper as _, connection::SimpleConnection as _,
};
use diesel_migrations::MigrationHarness as _;
use std::{fs, io, path};

pub const DB_FILENAME: &str = "daqstore.db";

const MIGRATIONS: diesel_migrations::EmbeddedMigrations =
    diesel_migrations::embed_migrations!("migrations");

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database filesystem error: {0}")]
    Io(#[from] io::Error),
    #[error("database connection pool error: {0}")]
    Pool(#[from] diesel::r2d2::PoolError),
    #[error("database query error: {0}")]
    Query(#[from] diesel::result::Error),
    #[error("database migration error: {0}")]
    Migration(String),
    #[error("database path is not valid UTF-8: {}", .0.display())]
    InvalidPath(path::PathBuf),
    #[error("invalid database value: {0}")]
    InvalidData(String),
}

#[derive(Debug)]
struct SqliteConnectionCustomizer;

impl diesel::r2d2::CustomizeConnection<diesel::SqliteConnection, diesel::r2d2::Error>
    for SqliteConnectionCustomizer
{
    fn on_acquire(&self, conn: &mut diesel::SqliteConnection) -> Result<(), diesel::r2d2::Error> {
        conn.batch_execute(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(diesel::r2d2::Error::QueryError)
    }
}

#[derive(Clone)]
pub struct Db {
    pool: diesel::r2d2::Pool<diesel::r2d2::ConnectionManager<diesel::SqliteConnection>>,
}

impl Db {
    /// Open or initialize the SQLite metadata database inside a store directory.
    pub fn open(store_dir: &path::Path) -> Result<Self, DbError> {
        fs::create_dir_all(store_dir)?;
        let db_path = store_dir.join(DB_FILENAME);
        let db_url = db_path
            .to_str()
            .ok_or_else(|| DbError::InvalidPath(db_path.clone()))?;

        let manager = diesel::r2d2::ConnectionManager::<diesel::SqliteConnection>::new(db_url);
        let pool = diesel::r2d2::Pool::builder()
            .connection_customizer(Box::new(SqliteConnectionCustomizer))
            .build(manager)?;

        {
            let mut conn = pool.get()?;
            // WAL is persistent in the database header, so set it once rather than per connection.
            conn.batch_execute("PRAGMA journal_mode = WAL;")?;
            conn.run_pending_migrations(MIGRATIONS)
                .map_err(|err| DbError::Migration(err.to_string()))?;
        }

        Ok(Self { pool })
    }

    fn conn(
        &self,
    ) -> Result<
        diesel::r2d2::PooledConnection<diesel::r2d2::ConnectionManager<diesel::SqliteConnection>>,
        DbError,
    > {
        Ok(self.pool.get()?)
    }

    pub fn upsert_asset(&self, asset: &db::models::Asset) -> Result<(), DbError> {
        diesel::insert_into(db::schema::assets::table)
            .values(asset)
            .on_conflict(db::schema::assets::asset_id)
            .do_update()
            .set(asset)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Option<db::models::Asset>, DbError> {
        Ok(db::schema::assets::table
            .find(asset_id)
            .select(db::models::Asset::as_select())
            .first(&mut self.conn()?)
            .optional()?)
    }

    pub fn ensure_track_day(&self, track_day: &db::models::TrackDay) -> Result<(), DbError> {
        diesel::insert_into(db::schema::track_days::table)
            .values(track_day)
            .on_conflict(db::schema::track_days::day_id)
            .do_nothing()
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn upsert_track_day(&self, track_day: &db::models::TrackDay) -> Result<(), DbError> {
        diesel::insert_into(db::schema::track_days::table)
            .values(track_day)
            .on_conflict(db::schema::track_days::day_id)
            .do_update()
            .set(track_day)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn get_track_day(&self, day_id: &str) -> Result<Option<db::models::TrackDay>, DbError> {
        Ok(db::schema::track_days::table
            .find(day_id)
            .select(db::models::TrackDay::as_select())
            .first(&mut self.conn()?)
            .optional()?)
    }

    pub fn list_track_days(&self) -> Result<Vec<db::models::TrackDay>, DbError> {
        Ok(db::schema::track_days::table
            .order((
                db::schema::track_days::date_iso.desc(),
                db::schema::track_days::day_id.asc(),
            ))
            .select(db::models::TrackDay::as_select())
            .load(&mut self.conn()?)?)
    }

    pub fn delete_track_day(&self, day_id: &str) -> Result<usize, DbError> {
        Ok(
            diesel::delete(db::schema::track_days::table.find(day_id))
                .execute(&mut self.conn()?)?,
        )
    }

    pub fn upsert_partition(&self, partition: &db::models::Partition) -> Result<(), DbError> {
        diesel::insert_into(db::schema::partitions::table)
            .values(partition)
            .on_conflict(db::schema::partitions::partition_id)
            .do_update()
            .set(partition)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn get_partition(
        &self,
        partition_id: &str,
    ) -> Result<Option<db::models::Partition>, DbError> {
        Ok(db::schema::partitions::table
            .find(partition_id)
            .select(db::models::Partition::as_select())
            .first(&mut self.conn()?)
            .optional()?)
    }

    pub fn list_partitions_for_day(
        &self,
        day_id: &str,
    ) -> Result<Vec<db::models::Partition>, DbError> {
        Ok(db::schema::partitions::table
            .filter(db::schema::partitions::day_id.eq(day_id))
            .order((
                db::schema::partitions::start_utc_ms.asc(),
                db::schema::partitions::partition_id.asc(),
            ))
            .select(db::models::Partition::as_select())
            .load(&mut self.conn()?)?)
    }

    pub fn delete_partition(&self, partition_id: &str) -> Result<usize, DbError> {
        Ok(
            diesel::delete(db::schema::partitions::table.find(partition_id))
                .execute(&mut self.conn()?)?,
        )
    }

    pub fn upsert_superdbc_blob(&self, blob: &db::models::SuperDbcBlob) -> Result<(), DbError> {
        diesel::insert_into(db::schema::superdbc_blobs::table)
            .values(blob)
            .on_conflict(db::schema::superdbc_blobs::sha256)
            .do_update()
            .set(blob)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn get_superdbc_blob(
        &self,
        sha256: &str,
    ) -> Result<Option<db::models::SuperDbcBlob>, DbError> {
        Ok(db::schema::superdbc_blobs::table
            .find(sha256)
            .select(db::models::SuperDbcBlob::as_select())
            .first(&mut self.conn()?)
            .optional()?)
    }

    pub fn list_superdbc_blobs(&self) -> Result<Vec<db::models::SuperDbcBlob>, DbError> {
        Ok(db::schema::superdbc_blobs::table
            .order((
                db::schema::superdbc_blobs::created_at_ms.asc(),
                db::schema::superdbc_blobs::sha256.asc(),
            ))
            .select(db::models::SuperDbcBlob::as_select())
            .load(&mut self.conn()?)?)
    }

    pub fn upsert_raw_asset(&self, raw_asset: &db::models::RawAsset) -> Result<(), DbError> {
        diesel::insert_into(db::schema::raw_assets::table)
            .values(raw_asset)
            .on_conflict(db::schema::raw_assets::raw_hash)
            .do_update()
            .set(raw_asset)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    pub fn get_raw_asset(&self, raw_hash: &str) -> Result<Option<db::models::RawAsset>, DbError> {
        Ok(db::schema::raw_assets::table
            .find(raw_hash)
            .select(db::models::RawAsset::as_select())
            .first(&mut self.conn()?)
            .optional()?)
    }

    pub fn list_raw_assets_for_partition(
        &self,
        partition_id: &str,
    ) -> Result<Vec<db::models::RawAsset>, DbError> {
        Ok(db::schema::raw_assets::table
            .filter(db::schema::raw_assets::partition_id.eq(partition_id))
            .order((
                db::schema::raw_assets::filename.asc(),
                db::schema::raw_assets::raw_hash.asc(),
            ))
            .select(db::models::RawAsset::as_select())
            .load(&mut self.conn()?)?)
    }

    pub fn upsert_annotation(
        &self,
        annotation: &daqcore::annotation::Annotation,
    ) -> Result<(), DbError> {
        let row = AnnotationRow::from_core(annotation);
        diesel::insert_into(db::schema::annotations::table)
            .values(&row)
            .on_conflict(db::schema::annotations::annotation_id)
            .do_update()
            .set(&row)
            .execute(&mut self.conn()?)?;
        Ok(())
    }

    /// Insert or update an auto-generated annotation without ever overwriting a manual row.
    pub fn upsert_auto_annotation(
        &self,
        annotation: &daqcore::annotation::Annotation,
    ) -> Result<bool, DbError> {
        if annotation.source != daqcore::annotation::AnnotationSource::Auto {
            return Ok(false);
        }
        let row = AnnotationRow::from_core(annotation);
        let stmt = diesel::insert_into(db::schema::annotations::table)
            .values(&row)
            .on_conflict(db::schema::annotations::annotation_id)
            .do_update()
            .set(&row);
        let affected = diesel::query_dsl::methods::FilterDsl::filter(
            stmt,
            db::schema::annotations::source
                .eq(daqcore::annotation::AnnotationSource::Auto.as_str()),
        )
        .execute(&mut self.conn()?)?;
        Ok(affected > 0)
    }

    pub fn list_annotations_for_day(
        &self,
        day_id: &str,
    ) -> Result<Vec<daqcore::annotation::Annotation>, DbError> {
        let rows = db::schema::annotations::table
            .filter(db::schema::annotations::day_id.eq(day_id))
            .order((
                db::schema::annotations::start_utc_ms.asc(),
                db::schema::annotations::annotation_id.asc(),
            ))
            .select(AnnotationRow::as_select())
            .load(&mut self.conn()?)?;
        rows.into_iter().map(AnnotationRow::into_core).collect()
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
#[diesel(table_name = db::schema::annotations)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
#[diesel(treat_none_as_null = true)]
struct AnnotationRow {
    annotation_id: String,
    day_id: String,
    start_utc_ms: i64,
    end_utc_ms: Option<i64>,
    source: String,
    category: String,
    severity: Option<String>,
    label: String,
    notes: String,
    updated_at_ms: i64,
    deleted: bool,
}

impl AnnotationRow {
    fn from_core(annotation: &daqcore::annotation::Annotation) -> Self {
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

    fn into_core(self) -> Result<daqcore::annotation::Annotation, DbError> {
        let source = daqcore::annotation::AnnotationSource::parse(&self.source)
            .ok_or_else(|| DbError::InvalidData(format!("annotation source {:?}", self.source)))?;
        let severity = match self.severity {
            Some(raw) => Some(
                parse_fault_priority(&raw)
                    .ok_or_else(|| DbError::InvalidData(format!("annotation severity {raw:?}")))?,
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
