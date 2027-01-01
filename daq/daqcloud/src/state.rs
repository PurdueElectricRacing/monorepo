use crate::error;
use std::{num, path, sync};

/// Cap cached partition readers because each holds an active-signal set in RAM.
const PARTITION_READER_CACHE_CAP: num::NonZeroUsize = num::NonZeroUsize::new(64).expect("non-zero");

type ReaderCache = lru::LruCache<String, sync::Arc<daqstore::partition::reader::PartitionReader>>;

#[derive(Clone)]
pub struct AppState {
    pub db: daqstore::db::Db,
    pub superdbcs: daqstore::superdbc_archive::SuperDbcArchive,
    partitions_dir: path::PathBuf,
    readers: sync::Arc<sync::Mutex<ReaderCache>>,
}

impl AppState {
    pub fn open(store_dir: &path::Path) -> Result<Self, daqstore::db::DbError> {
        let db = daqstore::db::Db::open(store_dir)?;
        let superdbcs = daqstore::superdbc_archive::SuperDbcArchive::new(store_dir);
        let partitions_dir = store_dir.join(daqstore::partition::PARTITIONS_DIR_NAME);
        let readers = sync::Arc::new(sync::Mutex::new(lru::LruCache::new(
            PARTITION_READER_CACHE_CAP,
        )));
        Ok(Self {
            db,
            superdbcs,
            partitions_dir,
            readers,
        })
    }

    fn lock_readers(&self) -> sync::MutexGuard<'_, ReaderCache> {
        self.readers
            .lock()
            .unwrap_or_else(sync::PoisonError::into_inner)
    }

    /// Cache opened readers so tile requests do not rescan full_res.parquet on every fetch.
    pub fn partition_reader(
        &self,
        partition_id: &str,
    ) -> Result<sync::Arc<daqstore::partition::reader::PartitionReader>, error::ApiError> {
        daqstore::partition::validate_partition_id(partition_id)
            .map_err(|err| error::ApiError::BadRequest(err.to_string()))?;

        if let Some(reader) = self.lock_readers().get(partition_id).cloned() {
            return Ok(reader);
        }

        let partition_dir = self.partitions_dir.join(partition_id);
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

        self.lock_readers()
            .put(partition_id.to_owned(), sync::Arc::clone(&reader));
        Ok(reader)
    }
}
