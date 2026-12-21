pub mod models;
pub mod schema;

use crate::db;
use diesel::{
    ExpressionMethods as _, OptionalExtension as _, QueryDsl as _, RunQueryDsl as _,
    SelectableHelper as _, connection::SimpleConnection as _,
};
use diesel_migrations::MigrationHarness as _;
use std::{error, fmt, fs, io, path};

pub const DB_FILENAME: &str = "daqstore.db";

const MIGRATIONS: diesel_migrations::EmbeddedMigrations =
    diesel_migrations::embed_migrations!("migrations");

#[derive(Debug)]
pub enum DbError {
    Io(io::Error),
    Pool(diesel::r2d2::PoolError),
    Query(diesel::result::Error),
    Migration(String),
    InvalidPath(path::PathBuf),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "database filesystem error: {err}"),
            Self::Pool(err) => write!(f, "database connection pool error: {err}"),
            Self::Query(err) => write!(f, "database query error: {err}"),
            Self::Migration(msg) => write!(f, "database migration error: {msg}"),
            Self::InvalidPath(path) => {
                write!(f, "database path is not valid UTF-8: {}", path.display())
            }
        }
    }
}

impl error::Error for DbError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Pool(err) => Some(err),
            Self::Query(err) => Some(err),
            Self::Migration(_) | Self::InvalidPath(_) => None,
        }
    }
}

impl From<io::Error> for DbError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<diesel::r2d2::PoolError> for DbError {
    fn from(err: diesel::r2d2::PoolError) -> Self {
        Self::Pool(err)
    }
}

impl From<diesel::result::Error> for DbError {
    fn from(err: diesel::result::Error) -> Self {
        Self::Query(err)
    }
}

#[derive(Debug)]
struct SqliteConnectionCustomizer;

impl diesel::r2d2::CustomizeConnection<diesel::SqliteConnection, diesel::r2d2::Error>
    for SqliteConnectionCustomizer
{
    fn on_acquire(&self, conn: &mut diesel::SqliteConnection) -> Result<(), diesel::r2d2::Error> {
        // Set busy_timeout before WAL so concurrent openers wait instead of failing immediately.
        conn.batch_execute(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;",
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
        Self::open_file(&store_dir.join(DB_FILENAME))
    }

    /// Open or initialize the SQLite metadata database at an explicit file path.
    pub fn open_file(db_path: &path::Path) -> Result<Self, DbError> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let db_url = db_path
            .to_str()
            .ok_or_else(|| DbError::InvalidPath(db_path.to_path_buf()))?;

        let manager = diesel::r2d2::ConnectionManager::<diesel::SqliteConnection>::new(db_url);
        let pool = diesel::r2d2::Pool::builder()
            .connection_customizer(Box::new(SqliteConnectionCustomizer))
            .build(manager)?;

        {
            let mut conn = pool.get()?;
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

    /// Query the active SQLite journal mode (expected to be "wal").
    pub fn journal_mode(&self) -> Result<String, DbError> {
        #[derive(diesel::QueryableByName)]
        struct JournalModeRow {
            #[diesel(sql_type = diesel::sql_types::Text)]
            journal_mode: String,
        }

        let mut conn = self.conn()?;
        let row: JournalModeRow =
            diesel::sql_query("PRAGMA journal_mode;").get_result(&mut conn)?;
        Ok(row.journal_mode)
    }

    /// Ensure an asset row exists so foreign keys from track days and partitions succeed.
    pub fn ensure_asset(
        &self,
        asset_id: &str,
        name: &str,
        updated_at_ms: i64,
    ) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        let row = db::models::NewAsset {
            asset_id,
            name,
            description: "",
            params_json: "{}",
            updated_at_ms,
            deleted: false,
        };
        diesel::insert_into(db::schema::assets::table)
            .values(&row)
            .on_conflict(db::schema::assets::asset_id)
            .do_nothing()
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn upsert_track_day(&self, track_day: &db::models::TrackDay) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::track_days::table)
            .values(track_day)
            .on_conflict(db::schema::track_days::day_id)
            .do_update()
            .set(track_day)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn get_track_day(&self, day_id: &str) -> Result<Option<db::models::TrackDay>, DbError> {
        let mut conn = self.conn()?;
        let row = db::schema::track_days::table
            .find(day_id)
            .select(db::models::TrackDay::as_select())
            .first(&mut conn)
            .optional()?;
        Ok(row)
    }

    pub fn list_track_days(&self) -> Result<Vec<db::models::TrackDay>, DbError> {
        let mut conn = self.conn()?;
        let rows = db::schema::track_days::table
            .order((
                db::schema::track_days::date_iso.desc(),
                db::schema::track_days::day_id.asc(),
            ))
            .select(db::models::TrackDay::as_select())
            .load(&mut conn)?;
        Ok(rows)
    }

    pub fn delete_track_day(&self, day_id: &str) -> Result<usize, DbError> {
        let mut conn = self.conn()?;
        let deleted =
            diesel::delete(db::schema::track_days::table.find(day_id)).execute(&mut conn)?;
        Ok(deleted)
    }

    pub fn insert_partition(&self, partition: &db::models::Partition) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::partitions::table)
            .values(partition)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn upsert_partition(&self, partition: &db::models::Partition) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::partitions::table)
            .values(partition)
            .on_conflict(db::schema::partitions::partition_id)
            .do_update()
            .set(partition)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn get_partition(
        &self,
        partition_id: &str,
    ) -> Result<Option<db::models::Partition>, DbError> {
        let mut conn = self.conn()?;
        let row = db::schema::partitions::table
            .find(partition_id)
            .select(db::models::Partition::as_select())
            .first(&mut conn)
            .optional()?;
        Ok(row)
    }

    pub fn list_partitions_for_day(
        &self,
        day_id: &str,
    ) -> Result<Vec<db::models::Partition>, DbError> {
        let mut conn = self.conn()?;
        let rows = db::schema::partitions::table
            .filter(db::schema::partitions::day_id.eq(day_id))
            .order((
                db::schema::partitions::start_utc_ms.asc(),
                db::schema::partitions::partition_id.asc(),
            ))
            .select(db::models::Partition::as_select())
            .load(&mut conn)?;
        Ok(rows)
    }

    pub fn list_partitions(&self) -> Result<Vec<db::models::Partition>, DbError> {
        let mut conn = self.conn()?;
        let rows = db::schema::partitions::table
            .order((
                db::schema::partitions::start_utc_ms.asc(),
                db::schema::partitions::partition_id.asc(),
            ))
            .select(db::models::Partition::as_select())
            .load(&mut conn)?;
        Ok(rows)
    }

    pub fn delete_partition(&self, partition_id: &str) -> Result<usize, DbError> {
        let mut conn = self.conn()?;
        let deleted =
            diesel::delete(db::schema::partitions::table.find(partition_id)).execute(&mut conn)?;
        Ok(deleted)
    }

    pub fn upsert_superdbc_blob(&self, blob: &db::models::SuperDbcBlob) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::superdbc_blobs::table)
            .values(blob)
            .on_conflict(db::schema::superdbc_blobs::sha256)
            .do_update()
            .set(blob)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn get_superdbc_blob(
        &self,
        sha256: &str,
    ) -> Result<Option<db::models::SuperDbcBlob>, DbError> {
        let mut conn = self.conn()?;
        let row = db::schema::superdbc_blobs::table
            .find(sha256)
            .select(db::models::SuperDbcBlob::as_select())
            .first(&mut conn)
            .optional()?;
        Ok(row)
    }

    pub fn list_superdbc_blobs(&self) -> Result<Vec<db::models::SuperDbcBlob>, DbError> {
        let mut conn = self.conn()?;
        let rows = db::schema::superdbc_blobs::table
            .order((
                db::schema::superdbc_blobs::created_at_ms.asc(),
                db::schema::superdbc_blobs::sha256.asc(),
            ))
            .select(db::models::SuperDbcBlob::as_select())
            .load(&mut conn)?;
        Ok(rows)
    }

    pub fn insert_raw_asset(&self, raw_asset: &db::models::RawAsset) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::raw_assets::table)
            .values(raw_asset)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn upsert_raw_asset(&self, raw_asset: &db::models::RawAsset) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        diesel::insert_into(db::schema::raw_assets::table)
            .values(raw_asset)
            .on_conflict(db::schema::raw_assets::raw_hash)
            .do_update()
            .set(raw_asset)
            .execute(&mut conn)?;
        Ok(())
    }

    pub fn get_raw_asset(&self, raw_hash: &str) -> Result<Option<db::models::RawAsset>, DbError> {
        let mut conn = self.conn()?;
        let row = db::schema::raw_assets::table
            .find(raw_hash)
            .select(db::models::RawAsset::as_select())
            .first(&mut conn)
            .optional()?;
        Ok(row)
    }

    pub fn has_raw_asset(&self, raw_hash: &str) -> Result<bool, DbError> {
        Ok(self.get_raw_asset(raw_hash)?.is_some())
    }

    pub fn list_raw_assets_for_partition(
        &self,
        partition_id: &str,
    ) -> Result<Vec<db::models::RawAsset>, DbError> {
        let mut conn = self.conn()?;
        let rows = db::schema::raw_assets::table
            .filter(db::schema::raw_assets::partition_id.eq(partition_id))
            .order((
                db::schema::raw_assets::filename.asc(),
                db::schema::raw_assets::raw_hash.asc(),
            ))
            .select(db::models::RawAsset::as_select())
            .load(&mut conn)?;
        Ok(rows)
    }
}
