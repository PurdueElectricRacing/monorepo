pub mod reader;
pub mod writer;

use std::{io, path, sync};

pub const PARTITIONS_DIR_NAME: &str = "partitions";
pub const FULL_RES_FILE: &str = "full_res.parquet";
pub const OVERVIEW_10HZ_FILE: &str = "overview_10hz.parquet";
pub const OVERVIEW_1HZ_FILE: &str = "overview_1hz.parquet";
pub const STATES_FILE: &str = "states.parquet";

pub const PARTITION_FILES: [&str; 4] = [
    FULL_RES_FILE,
    OVERVIEW_10HZ_FILE,
    OVERVIEW_1HZ_FILE,
    STATES_FILE,
];

pub const DEFAULT_MAX_ROW_GROUP_SIZE: usize = 65_536;

/// Inclusive UTC millisecond query bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum PartitionError {
    #[error("parquet filesystem error: {0}")]
    Io(#[from] io::Error),
    #[error("arrow error: {0}")]
    Arrow(#[from] arrow::error::ArrowError),
    #[error("parquet format error: {0}")]
    Parquet(#[from] parquet::errors::ParquetError),
    #[error("invalid partition id: {0:?}")]
    InvalidPartitionId(String),
    #[error("invalid partition time range: start {start_utc_ms} ms > end {end_utc_ms} ms")]
    InvalidTimeRange { start_utc_ms: i64, end_utc_ms: i64 },
    #[error("partition span {span_ms} ms exceeds maximum {max_span_ms} ms")]
    SpanTooLarge { span_ms: i64, max_span_ms: i64 },
    #[error("partition directory missing required file: {}", .0.display())]
    MissingFile(path::PathBuf),
    #[error("invalid parquet column layout: {0}")]
    InvalidColumn(&'static str),
}

pub fn validate_partition_id(partition_id: &str) -> Result<(), PartitionError> {
    if partition_id.is_empty()
        || partition_id.starts_with('.')
        || partition_id.contains('/')
        || partition_id.contains('\\')
        || partition_id.contains("..")
        || partition_id.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(PartitionError::InvalidPartitionId(partition_id.to_owned()));
    }
    Ok(())
}

pub fn is_complete_partition_dir(dir: &path::Path) -> bool {
    dir.is_dir()
        && PARTITION_FILES
            .iter()
            .all(|file_name| dir.join(file_name).is_file())
}

fn dict_utf8_field(name: &str) -> arrow::datatypes::Field {
    arrow::datatypes::Field::new(
        name,
        arrow::datatypes::DataType::Dictionary(
            Box::new(arrow::datatypes::DataType::Int32),
            Box::new(arrow::datatypes::DataType::Utf8),
        ),
        false,
    )
}

pub fn full_res_schema() -> sync::Arc<arrow::datatypes::Schema> {
    sync::Arc::new(arrow::datatypes::Schema::new(vec![
        dict_utf8_field("raw_signal"),
        arrow::datatypes::Field::new("frame_idx", arrow::datatypes::DataType::UInt32, false),
        arrow::datatypes::Field::new("utc_ms", arrow::datatypes::DataType::Int64, false),
        arrow::datatypes::Field::new("ticks_ms", arrow::datatypes::DataType::UInt32, false),
        arrow::datatypes::Field::new("value", arrow::datatypes::DataType::Float64, false),
    ]))
}

pub fn overview_schema() -> sync::Arc<arrow::datatypes::Schema> {
    sync::Arc::new(arrow::datatypes::Schema::new(vec![
        dict_utf8_field("raw_signal"),
        arrow::datatypes::Field::new("bucket_utc_ms", arrow::datatypes::DataType::Int64, false),
        arrow::datatypes::Field::new("min_val", arrow::datatypes::DataType::Float64, false),
        arrow::datatypes::Field::new("max_val", arrow::datatypes::DataType::Float64, false),
        arrow::datatypes::Field::new("mean_val", arrow::datatypes::DataType::Float64, false),
        arrow::datatypes::Field::new("count", arrow::datatypes::DataType::UInt32, false),
    ]))
}

pub fn states_schema() -> sync::Arc<arrow::datatypes::Schema> {
    sync::Arc::new(arrow::datatypes::Schema::new(vec![
        dict_utf8_field("raw_signal"),
        arrow::datatypes::Field::new("start_utc_ms", arrow::datatypes::DataType::Int64, false),
        arrow::datatypes::Field::new("end_utc_ms", arrow::datatypes::DataType::Int64, false),
        arrow::datatypes::Field::new("raw_int", arrow::datatypes::DataType::Int64, false),
        dict_utf8_field("label"),
    ]))
}
