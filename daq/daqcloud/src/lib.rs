pub mod consts;
pub mod error;
pub mod routes;

use std::{path, sync};

type ReaderCache = lru::LruCache<String, sync::Arc<daqstore::partition::reader::PartitionReader>>;

#[derive(Clone)]
pub struct AppState {
    db: daqstore::db::Db,
    superdbcs: daqstore::superdbc_archive::SuperDbcArchive,
    partitions_dir: path::PathBuf,
    readers: sync::Arc<sync::Mutex<ReaderCache>>,
}

impl AppState {
    pub fn open(store_dir: &path::Path) -> Result<Self, daqstore::db::DbError> {
        let db = daqstore::db::Db::open(store_dir)?;
        let superdbcs = daqstore::superdbc_archive::SuperDbcArchive::new(store_dir);
        let partitions_dir = store_dir.join(daqstore::partition::PARTITIONS_DIR_NAME);
        let readers = sync::Arc::new(sync::Mutex::new(lru::LruCache::new(
            consts::DEFAULT_PARTITION_READER_CACHE,
        )));
        Ok(Self {
            db,
            superdbcs,
            partitions_dir,
            readers,
        })
    }

    pub fn db(&self) -> &daqstore::db::Db {
        &self.db
    }

    pub fn superdbcs(&self) -> &daqstore::superdbc_archive::SuperDbcArchive {
        &self.superdbcs
    }

    /// Cache opened readers so tile requests do not rescan full_res.parquet on every fetch.
    pub fn partition_reader(
        &self,
        partition_id: &str,
    ) -> Result<sync::Arc<daqstore::partition::reader::PartitionReader>, error::ApiError> {
        daqstore::partition::validate_partition_id(partition_id)
            .map_err(|err| error::ApiError::BadRequest(err.to_string()))?;

        if let Some(reader) = self
            .readers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(partition_id)
            .cloned()
        {
            return Ok(reader);
        }

        let partition_dir = self.partitions_dir.join(partition_id);
        if !partition_dir.is_dir() {
            return Err(error::ApiError::NotFound(format!(
                "partition {partition_id:?} not found"
            )));
        }

        let reader = sync::Arc::new(
            daqstore::partition::reader::PartitionReader::open(&partition_dir).map_err(|err| {
                match err {
                    daqstore::partition::PartitionError::MissingFile(_) => {
                        error::ApiError::NotFound(format!("partition {partition_id:?} not found"))
                    }
                    other => error::ApiError::Internal(other.to_string()),
                }
            })?,
        );

        self.readers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .put(partition_id.to_owned(), sync::Arc::clone(&reader));
        Ok(reader)
    }
}

pub fn build_router(state: AppState) -> axum::Router {
    routes::router(state)
}
