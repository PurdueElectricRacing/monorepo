use crate::parquet;
use arrow::array::Array as _;
use std::collections::BTreeSet;
use std::{fs, path};

/// Reads slices from an immutable 4-file Parquet partition using row-group statistics pruning.
#[derive(Debug, Clone)]
pub struct PartitionReader {
    partition_dir: path::PathBuf,
    active_signals: BTreeSet<String>,
}

impl PartitionReader {
    /// Open a partition directory, verify all four Parquet files exist, and cache its active signal set.
    pub fn open(partition_dir: &path::Path) -> Result<Self, parquet::ParquetError> {
        for file_name in parquet::PARTITION_FILES {
            let file_path = partition_dir.join(file_name);
            if !file_path.is_file() {
                return Err(parquet::ParquetError::MissingFile(file_path));
            }
        }

        let active_signals = load_active_signals(&partition_dir.join(parquet::FULL_RES_FILE))?;
        Ok(Self {
            partition_dir: partition_dir.to_path_buf(),
            active_signals,
        })
    }

    pub fn partition_dir(&self) -> &path::Path {
        &self.partition_dir
    }

    pub fn active_signals(&self) -> &BTreeSet<String> {
        &self.active_signals
    }

    /// Return row-group indices in the selected numeric tier that may contain the requested signal and time range.
    pub fn matching_row_groups(
        &self,
        tier: daqcore::series::LodTier,
        raw_signal: &str,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<Vec<usize>, parquet::ParquetError> {
        if let Some(range) = time_range
            && range.start_utc_ms > range.end_utc_ms
        {
            return Ok(Vec::new());
        }

        let (file_name, ts_col) = match tier {
            daqcore::series::LodTier::FullRes => (parquet::FULL_RES_FILE, 2),
            daqcore::series::LodTier::Overview10Hz => (parquet::OVERVIEW_10HZ_FILE, 1),
            daqcore::series::LodTier::Overview1Hz => (parquet::OVERVIEW_1HZ_FILE, 1),
        };
        let file = fs::File::open(self.partition_dir.join(file_name))?;
        let builder =
            ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
        Ok(prune_row_groups(
            builder.metadata(),
            raw_signal,
            time_range.map(|range| (ts_col, ts_col, range)),
        ))
    }

    /// Return row-group indices in states.parquet that may overlap the requested signal and time range.
    pub fn matching_state_row_groups(
        &self,
        raw_signal: &str,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<Vec<usize>, parquet::ParquetError> {
        if let Some(range) = time_range
            && range.start_utc_ms > range.end_utc_ms
        {
            return Ok(Vec::new());
        }

        let file = fs::File::open(self.partition_dir.join(parquet::STATES_FILE))?;
        let builder =
            ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
        Ok(prune_row_groups(
            builder.metadata(),
            raw_signal,
            time_range.map(|range| (1, 2, range)),
        ))
    }

    /// Read a numeric signal slice at the requested LOD tier, pruned by row-group statistics.
    pub fn read_signal(
        &self,
        raw_signal: &str,
        tier: daqcore::series::LodTier,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<daqcore::series::SignalSeries, parquet::ParquetError> {
        if !self.active_signals.contains(raw_signal)
            || time_range.is_some_and(|range| range.start_utc_ms > range.end_utc_ms)
        {
            return Ok(empty_series_for_tier(tier));
        }

        match tier {
            daqcore::series::LodTier::FullRes => self.read_full_res(raw_signal, time_range),
            daqcore::series::LodTier::Overview10Hz => {
                self.read_overview(parquet::OVERVIEW_10HZ_FILE, raw_signal, time_range)
            }
            daqcore::series::LodTier::Overview1Hz => {
                self.read_overview(parquet::OVERVIEW_1HZ_FILE, raw_signal, time_range)
            }
        }
    }

    /// Read RLE discrete state intervals for one signal, pruned by row-group statistics.
    pub fn read_states(
        &self,
        raw_signal: &str,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<daqcore::series::SignalSeries, parquet::ParquetError> {
        if !self.active_signals.contains(raw_signal)
            || time_range.is_some_and(|range| range.start_utc_ms > range.end_utc_ms)
        {
            return Ok(daqcore::series::SignalSeries::Discrete {
                start_utc_ms: Vec::new(),
                end_utc_ms: Vec::new(),
                raw_int: Vec::new(),
                labels: Vec::new(),
            });
        }

        let file = fs::File::open(self.partition_dir.join(parquet::STATES_FILE))?;
        let builder =
            ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
        let row_groups = prune_row_groups(
            builder.metadata(),
            raw_signal,
            time_range.map(|range| (1, 2, range)),
        );
        if row_groups.is_empty() {
            return Ok(daqcore::series::SignalSeries::Discrete {
                start_utc_ms: Vec::new(),
                end_utc_ms: Vec::new(),
                raw_int: Vec::new(),
                labels: Vec::new(),
            });
        }

        let mask =
            ::parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), [0, 1, 2, 3, 4]);
        let reader = builder
            .with_row_groups(row_groups)
            .with_projection(mask)
            .build()?;

        let mut start_utc_ms = Vec::new();
        let mut end_utc_ms = Vec::new();
        let mut raw_int = Vec::new();
        let mut labels = Vec::new();
        let mut found_any = false;

        for batch_result in reader {
            let batch = batch_result?;
            let sig_col = downcast_dict_col(
                batch.column(0).as_ref(),
                "states col 0 must be Dictionary<Int32, Utf8>",
            )?;
            let Some(target_key) = find_dictionary_key(sig_col, raw_signal)? else {
                if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                    break;
                }
                continue;
            };

            let start_col =
                downcast_i64_col(batch.column(1).as_ref(), "start_utc_ms must be Int64")?;
            let end_col = downcast_i64_col(batch.column(2).as_ref(), "end_utc_ms must be Int64")?;
            let raw_col = downcast_i64_col(batch.column(3).as_ref(), "raw_int must be Int64")?;
            let label_col = downcast_dict_col(
                batch.column(4).as_ref(),
                "states label must be Dictionary<Int32, Utf8>",
            )?;
            let label_values = dict_string_values(label_col, "states label values must be Utf8")?;

            let sig_keys = sig_col.keys().values();
            let starts = start_col.values();
            let ends = end_col.values();
            let raws = raw_col.values();
            let label_keys = label_col.keys().values();

            if let Some(first_idx) = sig_keys.iter().position(|&k| k == target_key) {
                found_any = true;
                let last_idx = sig_keys
                    .iter()
                    .rposition(|&k| k == target_key)
                    .unwrap_or(first_idx);
                for row in first_idx..=last_idx {
                    if sig_keys[row] != target_key {
                        continue;
                    }
                    let start = starts[row];
                    let end = ends[row];
                    if let Some(range) = time_range
                        && (end < range.start_utc_ms || start > range.end_utc_ms)
                    {
                        continue;
                    }
                    let label_idx = usize::try_from(label_keys[row]).map_err(|_| {
                        parquet::ParquetError::InvalidColumn(
                            "negative dictionary key in states label column",
                        )
                    })?;
                    if label_idx >= label_values.len() {
                        return Err(parquet::ParquetError::InvalidColumn(
                            "out-of-bounds dictionary key in states label column",
                        ));
                    }
                    start_utc_ms.push(start);
                    end_utc_ms.push(end);
                    raw_int.push(raws[row]);
                    labels.push(label_values.value(label_idx).to_owned());
                }
                if last_idx + 1 < batch.num_rows() {
                    break;
                }
            } else if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                break;
            }
        }

        Ok(daqcore::series::SignalSeries::Discrete {
            start_utc_ms,
            end_utc_ms,
            raw_int,
            labels,
        })
    }

    fn read_full_res(
        &self,
        raw_signal: &str,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<daqcore::series::SignalSeries, parquet::ParquetError> {
        let file = fs::File::open(self.partition_dir.join(parquet::FULL_RES_FILE))?;
        let builder =
            ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
        let row_groups = prune_row_groups(
            builder.metadata(),
            raw_signal,
            time_range.map(|range| (2, 2, range)),
        );
        if row_groups.is_empty() {
            return Ok(daqcore::series::SignalSeries::Raw {
                utc_ms: Vec::new(),
                values: Vec::new(),
            });
        }

        // Project only raw_signal, utc_ms, and value; skip frame_idx and ticks_ms.
        let mask = ::parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), [0, 2, 4]);
        let reader = builder
            .with_row_groups(row_groups)
            .with_projection(mask)
            .build()?;

        let mut utc_ms = Vec::new();
        let mut values = Vec::new();
        let mut found_any = false;

        for batch_result in reader {
            let batch = batch_result?;
            let sig_col = downcast_dict_col(
                batch.column(0).as_ref(),
                "full_res col 0 must be Dictionary<Int32, Utf8>",
            )?;
            let Some(target_key) = find_dictionary_key(sig_col, raw_signal)? else {
                if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                    break;
                }
                continue;
            };

            let utc_col = downcast_i64_col(batch.column(1).as_ref(), "utc_ms must be Int64")?;
            let val_col = downcast_f64_col(batch.column(2).as_ref(), "value must be Float64")?;

            let keys = sig_col.keys().values();
            let timestamps = utc_col.values();
            let vals = val_col.values();

            if let Some(first_idx) = keys.iter().position(|&k| k == target_key) {
                found_any = true;
                let last_idx = keys
                    .iter()
                    .rposition(|&k| k == target_key)
                    .unwrap_or(first_idx);
                for row in first_idx..=last_idx {
                    if keys[row] != target_key {
                        continue;
                    }
                    let ts = timestamps[row];
                    if let Some(range) = time_range {
                        if ts < range.start_utc_ms {
                            continue;
                        }
                        if ts > range.end_utc_ms {
                            break;
                        }
                    }
                    utc_ms.push(ts);
                    values.push(vals[row]);
                }
                if last_idx + 1 < batch.num_rows() {
                    break;
                }
            } else if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                break;
            }
        }

        Ok(daqcore::series::SignalSeries::Raw { utc_ms, values })
    }

    fn read_overview(
        &self,
        file_name: &str,
        raw_signal: &str,
        time_range: Option<parquet::TimeRange>,
    ) -> Result<daqcore::series::SignalSeries, parquet::ParquetError> {
        let file = fs::File::open(self.partition_dir.join(file_name))?;
        let builder =
            ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
        let row_groups = prune_row_groups(
            builder.metadata(),
            raw_signal,
            time_range.map(|range| (1, 1, range)),
        );
        if row_groups.is_empty() {
            return Ok(daqcore::series::SignalSeries::Envelope {
                bucket_utc_ms: Vec::new(),
                min: Vec::new(),
                max: Vec::new(),
                mean: Vec::new(),
            });
        }

        // Project raw_signal, bucket_utc_ms, min_val, max_val, mean_val; skip count.
        let mask =
            ::parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), [0, 1, 2, 3, 4]);
        let reader = builder
            .with_row_groups(row_groups)
            .with_projection(mask)
            .build()?;

        let mut bucket_utc_ms = Vec::new();
        let mut min = Vec::new();
        let mut max = Vec::new();
        let mut mean = Vec::new();
        let mut found_any = false;

        for batch_result in reader {
            let batch = batch_result?;
            let sig_col = downcast_dict_col(
                batch.column(0).as_ref(),
                "overview col 0 must be Dictionary<Int32, Utf8>",
            )?;
            let Some(target_key) = find_dictionary_key(sig_col, raw_signal)? else {
                if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                    break;
                }
                continue;
            };

            let bucket_col =
                downcast_i64_col(batch.column(1).as_ref(), "bucket_utc_ms must be Int64")?;
            let min_col = downcast_f64_col(batch.column(2).as_ref(), "min_val must be Float64")?;
            let max_col = downcast_f64_col(batch.column(3).as_ref(), "max_val must be Float64")?;
            let mean_col = downcast_f64_col(batch.column(4).as_ref(), "mean_val must be Float64")?;

            let keys = sig_col.keys().values();
            let buckets = bucket_col.values();
            let mins = min_col.values();
            let maxs = max_col.values();
            let means = mean_col.values();

            if let Some(first_idx) = keys.iter().position(|&k| k == target_key) {
                found_any = true;
                let last_idx = keys
                    .iter()
                    .rposition(|&k| k == target_key)
                    .unwrap_or(first_idx);
                for row in first_idx..=last_idx {
                    if keys[row] != target_key {
                        continue;
                    }
                    let ts = buckets[row];
                    if let Some(range) = time_range {
                        if ts < range.start_utc_ms {
                            continue;
                        }
                        if ts > range.end_utc_ms {
                            break;
                        }
                    }
                    bucket_utc_ms.push(ts);
                    min.push(mins[row]);
                    max.push(maxs[row]);
                    mean.push(means[row]);
                }
                if last_idx + 1 < batch.num_rows() {
                    break;
                }
            } else if found_any || batch_passed_sorted_signal(sig_col, raw_signal) {
                break;
            }
        }

        Ok(daqcore::series::SignalSeries::Envelope {
            bucket_utc_ms,
            min,
            max,
            mean,
        })
    }
}

fn empty_series_for_tier(tier: daqcore::series::LodTier) -> daqcore::series::SignalSeries {
    match tier {
        daqcore::series::LodTier::FullRes => daqcore::series::SignalSeries::Raw {
            utc_ms: Vec::new(),
            values: Vec::new(),
        },
        daqcore::series::LodTier::Overview10Hz | daqcore::series::LodTier::Overview1Hz => {
            daqcore::series::SignalSeries::Envelope {
                bucket_utc_ms: Vec::new(),
                min: Vec::new(),
                max: Vec::new(),
                mean: Vec::new(),
            }
        }
    }
}

fn load_active_signals(
    full_res_path: &path::Path,
) -> Result<BTreeSet<String>, parquet::ParquetError> {
    let file = fs::File::open(full_res_path)?;
    let builder = ::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)?;
    let mask = ::parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), [0]);
    let reader = builder.with_projection(mask).build()?;

    let mut signals = BTreeSet::new();
    for batch_result in reader {
        let batch = batch_result?;
        if batch.num_rows() == 0 {
            continue;
        }
        let sig_col = downcast_dict_col(
            batch.column(0).as_ref(),
            "full_res col 0 must be Dictionary<Int32, Utf8>",
        )?;
        let values = dict_string_values(sig_col, "raw_signal dictionary values must be Utf8")?;
        for idx in 0..values.len() {
            if !values.is_null(idx) {
                signals.insert(values.value(idx).to_owned());
            }
        }
    }

    Ok(signals)
}

fn prune_row_groups(
    metadata: &::parquet::file::metadata::ParquetMetaData,
    target_signal: &str,
    time_filter: Option<(usize, usize, parquet::TimeRange)>,
) -> Vec<usize> {
    let target_bytes = target_signal.as_bytes();
    let row_groups = metadata.row_groups();
    let mut matching = Vec::with_capacity(row_groups.len());

    for (idx, rg) in row_groups.iter().enumerate() {
        if rg.columns().is_empty() {
            matching.push(idx);
            continue;
        }

        if let Some(::parquet::file::statistics::Statistics::ByteArray(stats)) =
            rg.column(0).statistics()
            && let (Some(min_ba), Some(max_ba)) = (stats.min_opt(), stats.max_opt())
            && (target_bytes < min_ba.data() || target_bytes > max_ba.data())
        {
            continue;
        }

        if let Some((start_col, end_col, range)) = time_filter {
            if let Some(col_meta) = rg.columns().get(start_col)
                && let Some(::parquet::file::statistics::Statistics::Int64(stats)) =
                    col_meta.statistics()
                && let Some(&min_start) = stats.min_opt()
                && min_start > range.end_utc_ms
            {
                continue;
            }
            if let Some(col_meta) = rg.columns().get(end_col)
                && let Some(::parquet::file::statistics::Statistics::Int64(stats)) =
                    col_meta.statistics()
                && let Some(&max_end) = stats.max_opt()
                && max_end < range.start_utc_ms
            {
                continue;
            }
        }

        matching.push(idx);
    }

    matching
}

fn find_dictionary_key(
    dict_col: &arrow::array::DictionaryArray<arrow::datatypes::Int32Type>,
    target_signal: &str,
) -> Result<Option<i32>, parquet::ParquetError> {
    let values = dict_string_values(dict_col, "raw_signal dictionary values must be Utf8")?;
    for idx in 0..values.len() {
        if !values.is_null(idx) && values.value(idx) == target_signal {
            return Ok(Some(idx as i32));
        }
    }
    Ok(None)
}

fn batch_passed_sorted_signal(
    dict_col: &arrow::array::DictionaryArray<arrow::datatypes::Int32Type>,
    target_signal: &str,
) -> bool {
    let Some(values) = dict_col
        .values()
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
    else {
        return false;
    };
    let keys = dict_col.keys().values();
    let dict_len = values.len();
    for row in (0..dict_col.len()).rev() {
        if dict_col.is_null(row) {
            continue;
        }
        if let Ok(key_idx) = usize::try_from(keys[row])
            && key_idx < dict_len
        {
            return values.value(key_idx) > target_signal;
        }
        break;
    }
    false
}

fn downcast_dict_col<'a>(
    col: &'a dyn arrow::array::Array,
    err_msg: &'static str,
) -> Result<&'a arrow::array::DictionaryArray<arrow::datatypes::Int32Type>, parquet::ParquetError> {
    col.as_any()
        .downcast_ref::<arrow::array::DictionaryArray<arrow::datatypes::Int32Type>>()
        .ok_or(parquet::ParquetError::InvalidColumn(err_msg))
}

fn dict_string_values<'a>(
    dict_col: &'a arrow::array::DictionaryArray<arrow::datatypes::Int32Type>,
    err_msg: &'static str,
) -> Result<&'a arrow::array::StringArray, parquet::ParquetError> {
    dict_col
        .values()
        .as_any()
        .downcast_ref::<arrow::array::StringArray>()
        .ok_or(parquet::ParquetError::InvalidColumn(err_msg))
}

fn downcast_i64_col<'a>(
    col: &'a dyn arrow::array::Array,
    err_msg: &'static str,
) -> Result<&'a arrow::array::Int64Array, parquet::ParquetError> {
    col.as_any()
        .downcast_ref::<arrow::array::Int64Array>()
        .ok_or(parquet::ParquetError::InvalidColumn(err_msg))
}

fn downcast_f64_col<'a>(
    col: &'a dyn arrow::array::Array,
    err_msg: &'static str,
) -> Result<&'a arrow::array::Float64Array, parquet::ParquetError> {
    col.as_any()
        .downcast_ref::<arrow::array::Float64Array>()
        .ok_or(parquet::ParquetError::InvalidColumn(err_msg))
}
