use crate::error;
use std::path;

#[derive(Clone)]
pub struct AppState {
    pub db: daqstore::db::Db,
    pub superdbcs: daqstore::superdbc_archive::SuperDbcArchive,
    partitions_dir: path::PathBuf,
}

impl AppState {
    pub fn open(store_dir: &path::Path) -> Result<Self, daqstore::db::DbError> {
        Ok(Self {
            db: daqstore::db::Db::open(store_dir)?,
            superdbcs: daqstore::superdbc_archive::SuperDbcArchive::new(store_dir),
            partitions_dir: store_dir.join(daqstore::partition::PARTITIONS_DIR_NAME),
        })
    }

    pub fn partition_reader(
        &self,
        partition_id: &str,
    ) -> Result<daqstore::partition::reader::PartitionReader, error::ApiError> {
        daqstore::partition::validate_partition_id(partition_id)
            .map_err(|err| error::ApiError::BadRequest(err.to_string()))?;

        let partition_dir = self.partitions_dir.join(partition_id);
        daqstore::partition::reader::PartitionReader::open(&partition_dir).map_err(
            |err| match err {
                daqstore::partition::PartitionError::MissingFile(_) => {
                    error::ApiError::NotFound(format!("partition {partition_id:?} not found"))
                }
                other => error::ApiError::Internal(other.to_string()),
            },
        )
    }
}
