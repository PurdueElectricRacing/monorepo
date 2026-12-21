use crate::parquet;
use std::collections::BTreeMap;
use std::{fs, io, path, process, sync};

static NEXT_TEMP_ID: sync::atomic::AtomicU64 = sync::atomic::AtomicU64::new(0);

/// Writes immutable 4-file Zstd Parquet partition directories without a manifest.json.
#[derive(Debug, Clone)]
pub struct PartitionWriter {
    partitions_dir: path::PathBuf,
    max_row_group_size: usize,
}

impl PartitionWriter {
    pub fn new(store_dir: &path::Path) -> Self {
        Self {
            partitions_dir: store_dir.join(parquet::PARTITIONS_DIR_NAME),
            max_row_group_size: parquet::DEFAULT_MAX_ROW_GROUP_SIZE,
        }
    }

    pub fn with_max_row_group_size(mut self, max_row_group_size: usize) -> Self {
        self.max_row_group_size = max_row_group_size.max(1);
        self
    }

    pub fn partition_dir(
        &self,
        partition_id: &str,
    ) -> Result<path::PathBuf, parquet::ParquetError> {
        parquet::validate_partition_id(partition_id)?;
        Ok(self.partitions_dir.join(partition_id))
    }

    /// Atomically stage and publish all four Parquet files for one decoded partition.
    ///
    /// Existing complete partitions are treated as immutable and returned without rewriting.
    pub fn write_partition(
        &self,
        partition_id: &str,
        partition: &daqcore::ingest::decode::DecodedPartition,
    ) -> Result<path::PathBuf, parquet::ParquetError> {
        let dest_dir = self.partition_dir(partition_id)?;

        if partition.end_utc_ms >= partition.start_utc_ms {
            let span_ms = partition.end_utc_ms.saturating_sub(partition.start_utc_ms);
            if span_ms > daqcore::ingest::MAX_PARTITION_SPAN_MS {
                return Err(parquet::ParquetError::SpanTooLarge {
                    span_ms,
                    max_span_ms: daqcore::ingest::MAX_PARTITION_SPAN_MS,
                });
            }
        }

        fs::create_dir_all(&self.partitions_dir)?;

        if dest_dir.exists() {
            if is_complete_partition_dir(&dest_dir) {
                return Ok(dest_dir);
            }
            return Err(parquet::ParquetError::Io(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "destination exists but is not a complete partition: {}",
                    dest_dir.display()
                ),
            )));
        }

        // Stage inside partitions/ so the final rename stays atomic on the same filesystem.
        let temp_dir = self.create_temp_dir(partition_id);
        let write_result = (|| -> Result<(), parquet::ParquetError> {
            fs::create_dir(&temp_dir)?;
            self.write_full_res(&temp_dir.join(parquet::FULL_RES_FILE), partition)?;

            let buckets_10hz =
                daqcore::ingest::lod::bucket_partition(partition, daqcore::ingest::BUCKET_10HZ_MS);
            self.write_overview(&temp_dir.join(parquet::OVERVIEW_10HZ_FILE), &buckets_10hz)?;

            let buckets_1hz =
                daqcore::ingest::lod::bucket_partition(partition, daqcore::ingest::BUCKET_1HZ_MS);
            self.write_overview(&temp_dir.join(parquet::OVERVIEW_1HZ_FILE), &buckets_1hz)?;

            let states = daqcore::ingest::states::extract_partition_states(partition);
            self.write_states(&temp_dir.join(parquet::STATES_FILE), &states)?;

            fs::rename(&temp_dir, &dest_dir)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(err);
        }

        Ok(dest_dir)
    }

    fn writer_properties(
        &self,
        sorting_columns: Vec<::parquet::format::SortingColumn>,
    ) -> ::parquet::file::properties::WriterProperties {
        ::parquet::file::properties::WriterProperties::builder()
            .set_compression(::parquet::basic::Compression::ZSTD(
                ::parquet::basic::ZstdLevel::default(),
            ))
            .set_statistics_enabled(::parquet::file::properties::EnabledStatistics::Page)
            .set_sorting_columns(Some(sorting_columns))
            .set_max_row_group_size(self.max_row_group_size)
            .build()
    }

    fn write_full_res(
        &self,
        target_path: &path::Path,
        partition: &daqcore::ingest::decode::DecodedPartition,
    ) -> Result<(), parquet::ParquetError> {
        let schema = parquet::full_res_schema();
        let total_rows: usize = partition
            .columns
            .values()
            .map(|col| col.samples.len())
            .sum();

        let mut raw_signal_builder = arrow::array::StringDictionaryBuilder::<
            arrow::datatypes::Int32Type,
        >::with_capacity(
            total_rows, partition.columns.len().max(1), 1024
        );
        let mut frame_idx_builder = arrow::array::UInt32Builder::with_capacity(total_rows);
        let mut utc_ms_builder = arrow::array::Int64Builder::with_capacity(total_rows);
        let mut ticks_ms_builder = arrow::array::UInt32Builder::with_capacity(total_rows);
        let mut value_builder = arrow::array::Float64Builder::with_capacity(total_rows);

        for (raw_signal, column) in &partition.columns {
            for sample in &column.samples {
                raw_signal_builder.append_value(raw_signal);
                frame_idx_builder.append_value(sample.frame_idx);
                utc_ms_builder.append_value(sample.utc_ms);
                ticks_ms_builder.append_value(sample.ticks_ms);
                value_builder.append_value(sample.value);
            }
        }

        let batch = arrow::record_batch::RecordBatch::try_new(
            sync::Arc::clone(&schema),
            vec![
                sync::Arc::new(raw_signal_builder.finish()),
                sync::Arc::new(frame_idx_builder.finish()),
                sync::Arc::new(utc_ms_builder.finish()),
                sync::Arc::new(ticks_ms_builder.finish()),
                sync::Arc::new(value_builder.finish()),
            ],
        )?;

        let props = self.writer_properties(vec![
            ::parquet::format::SortingColumn::new(0, false, false),
            ::parquet::format::SortingColumn::new(2, false, false),
            ::parquet::format::SortingColumn::new(1, false, false),
        ]);
        write_record_batch(target_path, schema, &batch, props)
    }

    fn write_overview(
        &self,
        target_path: &path::Path,
        buckets_by_signal: &BTreeMap<String, Vec<daqcore::ingest::lod::LodBucket>>,
    ) -> Result<(), parquet::ParquetError> {
        let schema = parquet::overview_schema();
        let total_rows: usize = buckets_by_signal.values().map(Vec::len).sum();

        let mut raw_signal_builder = arrow::array::StringDictionaryBuilder::<
            arrow::datatypes::Int32Type,
        >::with_capacity(
            total_rows, buckets_by_signal.len().max(1), 1024
        );
        let mut bucket_utc_ms_builder = arrow::array::Int64Builder::with_capacity(total_rows);
        let mut min_val_builder = arrow::array::Float64Builder::with_capacity(total_rows);
        let mut max_val_builder = arrow::array::Float64Builder::with_capacity(total_rows);
        let mut mean_val_builder = arrow::array::Float64Builder::with_capacity(total_rows);
        let mut count_builder = arrow::array::UInt32Builder::with_capacity(total_rows);

        for (raw_signal, buckets) in buckets_by_signal {
            for bucket in buckets {
                raw_signal_builder.append_value(raw_signal);
                bucket_utc_ms_builder.append_value(bucket.bucket_utc_ms);
                min_val_builder.append_value(bucket.min_val);
                max_val_builder.append_value(bucket.max_val);
                mean_val_builder.append_value(bucket.mean_val);
                count_builder.append_value(bucket.count);
            }
        }

        let batch = arrow::record_batch::RecordBatch::try_new(
            sync::Arc::clone(&schema),
            vec![
                sync::Arc::new(raw_signal_builder.finish()),
                sync::Arc::new(bucket_utc_ms_builder.finish()),
                sync::Arc::new(min_val_builder.finish()),
                sync::Arc::new(max_val_builder.finish()),
                sync::Arc::new(mean_val_builder.finish()),
                sync::Arc::new(count_builder.finish()),
            ],
        )?;

        let props = self.writer_properties(vec![
            ::parquet::format::SortingColumn::new(0, false, false),
            ::parquet::format::SortingColumn::new(1, false, false),
        ]);
        write_record_batch(target_path, schema, &batch, props)
    }

    fn write_states(
        &self,
        target_path: &path::Path,
        states_by_signal: &BTreeMap<String, Vec<daqcore::ingest::states::StateInterval>>,
    ) -> Result<(), parquet::ParquetError> {
        let schema = parquet::states_schema();
        let total_rows: usize = states_by_signal.values().map(Vec::len).sum();

        let mut raw_signal_builder = arrow::array::StringDictionaryBuilder::<
            arrow::datatypes::Int32Type,
        >::with_capacity(
            total_rows, states_by_signal.len().max(1), 512
        );
        let mut start_utc_ms_builder = arrow::array::Int64Builder::with_capacity(total_rows);
        let mut end_utc_ms_builder = arrow::array::Int64Builder::with_capacity(total_rows);
        let mut raw_int_builder = arrow::array::Int64Builder::with_capacity(total_rows);
        let mut label_builder =
            arrow::array::StringDictionaryBuilder::<arrow::datatypes::Int32Type>::with_capacity(
                total_rows, 32, 512,
            );

        for (raw_signal, intervals) in states_by_signal {
            for interval in intervals {
                raw_signal_builder.append_value(raw_signal);
                start_utc_ms_builder.append_value(interval.start_utc_ms);
                end_utc_ms_builder.append_value(interval.end_utc_ms);
                raw_int_builder.append_value(interval.raw_int);
                label_builder.append_value(&interval.label);
            }
        }

        let batch = arrow::record_batch::RecordBatch::try_new(
            sync::Arc::clone(&schema),
            vec![
                sync::Arc::new(raw_signal_builder.finish()),
                sync::Arc::new(start_utc_ms_builder.finish()),
                sync::Arc::new(end_utc_ms_builder.finish()),
                sync::Arc::new(raw_int_builder.finish()),
                sync::Arc::new(label_builder.finish()),
            ],
        )?;

        let props = self.writer_properties(vec![
            ::parquet::format::SortingColumn::new(0, false, false),
            ::parquet::format::SortingColumn::new(1, false, false),
        ]);
        write_record_batch(target_path, schema, &batch, props)
    }

    fn create_temp_dir(&self, partition_id: &str) -> path::PathBuf {
        let seq = NEXT_TEMP_ID.fetch_add(1, sync::atomic::Ordering::Relaxed);
        let pid = process::id();
        self.partitions_dir
            .join(format!(".{partition_id}.{pid}.{seq}.tmp"))
    }
}

fn is_complete_partition_dir(dir: &path::Path) -> bool {
    dir.is_dir()
        && parquet::PARTITION_FILES
            .iter()
            .all(|file_name| dir.join(file_name).is_file())
}

fn write_record_batch(
    target_path: &path::Path,
    schema: sync::Arc<arrow::datatypes::Schema>,
    batch: &arrow::record_batch::RecordBatch,
    props: ::parquet::file::properties::WriterProperties,
) -> Result<(), parquet::ParquetError> {
    let file = fs::File::create(target_path)?;
    let mut writer = ::parquet::arrow::ArrowWriter::try_new(file, schema, Some(props))?;
    writer.write(batch)?;
    writer.close()?;
    Ok(())
}
