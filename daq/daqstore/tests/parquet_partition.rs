use std::collections::{BTreeMap, BTreeSet};
use std::fs;

fn make_sample(
    frame_idx: u32,
    utc_ms: i64,
    ticks_ms: u32,
    value: f64,
    raw_int: i64,
    enum_label: Option<&str>,
) -> daqcore::ingest::decode::DecodedSample {
    daqcore::ingest::decode::DecodedSample {
        frame_idx,
        utc_ms,
        ticks_ms,
        value,
        raw_int,
        enum_label: enum_label.map(str::to_owned),
    }
}

fn build_sample_partition() -> daqcore::ingest::decode::DecodedPartition {
    let base_utc_ms = 1_776_000_000_000_i64;
    let mut columns = BTreeMap::new();

    // Multiple samples per 100 ms and 1000 ms bucket to verify min/max/mean envelopes.
    let mut voltage_samples = Vec::new();
    for i in 0..24_u32 {
        let offset_ms = i64::from(i) * 50;
        let value = 400.0 + f64::from(i % 5) * 2.5;
        voltage_samples.push(make_sample(
            i,
            base_utc_ms + offset_ms,
            1000 + i * 50,
            value,
            value as i64,
            None,
        ));
    }
    columns.insert(
        "pack_analog.pack_voltage".to_owned(),
        daqcore::ingest::decode::DecodedSignalColumn {
            is_discrete: false,
            is_fault_flag: false,
            samples: voltage_samples,
        },
    );

    let state_samples = vec![
        make_sample(100, base_utc_ms, 1000, 0.0, 0, Some("IDLE")),
        make_sample(101, base_utc_ms + 100, 1100, 0.0, 0, Some("IDLE")),
        make_sample(102, base_utc_ms + 300, 1300, 1.0, 1, Some("PRECHARGE")),
        make_sample(103, base_utc_ms + 600, 1600, 1.0, 1, Some("PRECHARGE")),
        make_sample(104, base_utc_ms + 900, 1900, 2.0, 2, Some("READY")),
        make_sample(105, base_utc_ms + 1200, 2200, 2.0, 2, Some("READY")),
    ];
    columns.insert(
        "main_state.car_state".to_owned(),
        daqcore::ingest::decode::DecodedSignalColumn {
            is_discrete: true,
            is_fault_flag: false,
            samples: state_samples,
        },
    );

    daqcore::ingest::decode::DecodedPartition {
        start_utc_ms: base_utc_ms,
        end_utc_ms: base_utc_ms + 1200,
        frame_count: 106,
        source_file_indices: vec![0],
        columns,
    }
}

#[test]
fn round_trip_four_files_no_manifest_and_exact_series() {
    let temp = tempfile::tempdir().expect("tempdir");
    let partition = build_sample_partition();
    let writer = daqstore::parquet::writer::PartitionWriter::new(temp.path());
    let partition_dir = writer
        .write_partition("epoch_1776000000000_abcdef012345", &partition)
        .expect("write partition");

    // Directory must contain strictly the 4 Parquet files and zero manifest.json.
    let mut entries: Vec<String> = fs::read_dir(&partition_dir)
        .expect("read partition dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec![
            "full_res.parquet",
            "overview_10hz.parquet",
            "overview_1hz.parquet",
            "states.parquet",
        ]
    );
    assert!(!partition_dir.join("manifest.json").exists());

    // No leftover temp staging directories in partitions/.
    let partitions_root_entries: Vec<_> = fs::read_dir(temp.path().join("partitions"))
        .expect("read partitions root")
        .collect();
    assert_eq!(partitions_root_entries.len(), 1);

    // Verify Zstd compression and Dictionary<Int32, Utf8> encoding on full_res and states.
    for file_name in daqstore::parquet::PARTITION_FILES {
        let file = fs::File::open(partition_dir.join(file_name)).expect("open parquet");
        let builder = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)
            .expect("read metadata");
        let arrow_schema = builder.schema();
        assert_eq!(
            arrow_schema.field(0).name(),
            "raw_signal",
            "{file_name} col 0 name"
        );
        assert_eq!(
            arrow_schema.field(0).data_type(),
            &arrow::datatypes::DataType::Dictionary(
                Box::new(arrow::datatypes::DataType::Int32),
                Box::new(arrow::datatypes::DataType::Utf8),
            ),
            "{file_name} raw_signal dict type"
        );
        if file_name == daqstore::parquet::FULL_RES_FILE {
            assert_eq!(arrow_schema.field(1).name(), "frame_idx");
            assert_eq!(
                arrow_schema.field(1).data_type(),
                &arrow::datatypes::DataType::UInt32
            );
        }
        if file_name == daqstore::parquet::STATES_FILE {
            assert_eq!(arrow_schema.field(4).name(), "label");
            assert_eq!(
                arrow_schema.field(4).data_type(),
                &arrow::datatypes::DataType::Dictionary(
                    Box::new(arrow::datatypes::DataType::Int32),
                    Box::new(arrow::datatypes::DataType::Utf8),
                )
            );
        }
        for rg in builder.metadata().row_groups() {
            for col in rg.columns() {
                assert_eq!(
                    col.compression(),
                    parquet::basic::Compression::ZSTD(parquet::basic::ZstdLevel::default()),
                    "{file_name} must be Zstd compressed"
                );
            }
        }
    }

    let reader = daqstore::parquet::reader::PartitionReader::open(&partition_dir)
        .expect("open partition reader");
    let expected_active: BTreeSet<String> = [
        "main_state.car_state".to_owned(),
        "pack_analog.pack_voltage".to_owned(),
    ]
    .into_iter()
    .collect();
    assert_eq!(reader.active_signals(), &expected_active);

    // Exact FullRes recovery.
    let expected_voltage = &partition.columns["pack_analog.pack_voltage"].samples;
    let full_res = reader
        .read_signal(
            "pack_analog.pack_voltage",
            daqcore::series::LodTier::FullRes,
            None,
        )
        .expect("read full_res");
    assert_eq!(
        full_res,
        daqcore::series::SignalSeries::Raw {
            utc_ms: expected_voltage.iter().map(|s| s.utc_ms).collect(),
            values: expected_voltage.iter().map(|s| s.value).collect(),
        }
    );

    // Exact Overview10Hz recovery.
    let expected_10hz = daqcore::ingest::lod::bucket_10hz(expected_voltage);
    let overview_10hz = reader
        .read_signal(
            "pack_analog.pack_voltage",
            daqcore::series::LodTier::Overview10Hz,
            None,
        )
        .expect("read 10hz");
    assert_eq!(
        overview_10hz,
        daqcore::series::SignalSeries::Envelope {
            bucket_utc_ms: expected_10hz.iter().map(|b| b.bucket_utc_ms).collect(),
            min: expected_10hz.iter().map(|b| b.min_val).collect(),
            max: expected_10hz.iter().map(|b| b.max_val).collect(),
            mean: expected_10hz.iter().map(|b| b.mean_val).collect(),
        }
    );

    // Exact Overview1Hz recovery.
    let expected_1hz = daqcore::ingest::lod::bucket_1hz(expected_voltage);
    let overview_1hz = reader
        .read_signal(
            "pack_analog.pack_voltage",
            daqcore::series::LodTier::Overview1Hz,
            None,
        )
        .expect("read 1hz");
    assert_eq!(
        overview_1hz,
        daqcore::series::SignalSeries::Envelope {
            bucket_utc_ms: expected_1hz.iter().map(|b| b.bucket_utc_ms).collect(),
            min: expected_1hz.iter().map(|b| b.min_val).collect(),
            max: expected_1hz.iter().map(|b| b.max_val).collect(),
            mean: expected_1hz.iter().map(|b| b.mean_val).collect(),
        }
    );

    // Exact RLE Discrete state recovery.
    let expected_states = daqcore::ingest::states::extract_rle_states(
        &partition.columns["main_state.car_state"].samples,
    );
    let states = reader
        .read_states("main_state.car_state", None)
        .expect("read states");
    assert_eq!(
        states,
        daqcore::series::SignalSeries::Discrete {
            start_utc_ms: expected_states.iter().map(|s| s.start_utc_ms).collect(),
            end_utc_ms: expected_states.iter().map(|s| s.end_utc_ms).collect(),
            raw_int: expected_states.iter().map(|s| s.raw_int).collect(),
            labels: expected_states.iter().map(|s| s.label.clone()).collect(),
        }
    );
}

#[test]
fn row_group_pruning_skips_irrelevant_signals_and_time_ranges() {
    let temp = tempfile::tempdir().expect("tempdir");
    let base_utc_ms = 1_776_000_100_000_i64;
    let mut columns = BTreeMap::new();

    for (sig_idx, sig_name) in ["alpha.sig", "beta.sig", "gamma.sig"].iter().enumerate() {
        let mut samples = Vec::new();
        for i in 0..12_u32 {
            let utc_ms = base_utc_ms + i64::from(i) * 100;
            let val = (sig_idx as f64) * 100.0 + f64::from(i);
            let label = if i % 2 == 0 { "LOW" } else { "HIGH" };
            samples.push(make_sample(
                (sig_idx as u32) * 100 + i,
                utc_ms,
                1000 + i * 100,
                val,
                i64::from(i),
                Some(label),
            ));
        }
        columns.insert(
            (*sig_name).to_owned(),
            daqcore::ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                is_fault_flag: false,
                samples,
            },
        );
    }

    let partition = daqcore::ingest::decode::DecodedPartition {
        start_utc_ms: base_utc_ms,
        end_utc_ms: base_utc_ms + 1100,
        frame_count: 36,
        source_file_indices: vec![0],
        columns,
    };

    // Small row-group size (4 rows) produces 9 row groups across the 36 rows.
    let writer =
        daqstore::parquet::writer::PartitionWriter::new(temp.path()).with_max_row_group_size(4);
    let partition_dir = writer
        .write_partition("pruning_test", &partition)
        .expect("write partition");

    let reader =
        daqstore::parquet::reader::PartitionReader::open(&partition_dir).expect("open reader");

    // Signal pruning on full_res: 36 rows / 4 per RG = 9 RGs, beta.sig occupies only RGs 3, 4, 5.
    let beta_rgs = reader
        .matching_row_groups(daqcore::series::LodTier::FullRes, "beta.sig", None)
        .expect("matching rgs");
    assert_eq!(beta_rgs, vec![3, 4, 5]);

    // Time-range pruning on full_res: [base+400 ..= base+700] matches only RG 4.
    let mid_range = daqstore::parquet::TimeRange {
        start_utc_ms: base_utc_ms + 400,
        end_utc_ms: base_utc_ms + 700,
    };
    let beta_mid_rgs = reader
        .matching_row_groups(
            daqcore::series::LodTier::FullRes,
            "beta.sig",
            Some(mid_range),
        )
        .expect("matching mid rgs");
    assert_eq!(beta_mid_rgs, vec![4]);

    let beta_mid = reader
        .read_signal(
            "beta.sig",
            daqcore::series::LodTier::FullRes,
            Some(mid_range),
        )
        .expect("read beta mid");
    assert_eq!(
        beta_mid,
        daqcore::series::SignalSeries::Raw {
            utc_ms: vec![
                base_utc_ms + 400,
                base_utc_ms + 500,
                base_utc_ms + 600,
                base_utc_ms + 700,
            ],
            values: vec![104.0, 105.0, 106.0, 107.0],
        }
    );

    // State pruning: overlapping interval query includes intervals that straddle range bounds.
    let state_range = daqstore::parquet::TimeRange {
        start_utc_ms: base_utc_ms + 450,
        end_utc_ms: base_utc_ms + 550,
    };
    let state_rgs = reader
        .matching_state_row_groups("beta.sig", Some(state_range))
        .expect("matching state rgs");
    assert_eq!(state_rgs, vec![4]);

    let state_slice = reader
        .read_states("beta.sig", Some(state_range))
        .expect("read beta states");
    assert_eq!(
        state_slice,
        daqcore::series::SignalSeries::Discrete {
            start_utc_ms: vec![base_utc_ms + 400, base_utc_ms + 500],
            end_utc_ms: vec![base_utc_ms + 500, base_utc_ms + 600],
            raw_int: vec![4, 5],
            labels: vec!["LOW".to_owned(), "HIGH".to_owned()],
        }
    );
}

#[test]
fn validation_idempotency_and_edge_cases() {
    let temp = tempfile::tempdir().expect("tempdir");
    let writer = daqstore::parquet::writer::PartitionWriter::new(temp.path());
    let empty_partition = daqcore::ingest::decode::DecodedPartition {
        start_utc_ms: 0,
        end_utc_ms: 0,
        frame_count: 0,
        source_file_indices: Vec::new(),
        columns: BTreeMap::new(),
    };

    for bad_id in ["", ".hidden", "../escape", "a/b", "a\\b"] {
        let err = writer
            .write_partition(bad_id, &empty_partition)
            .expect_err("invalid partition id must fail");
        assert!(matches!(
            err,
            daqstore::parquet::ParquetError::InvalidPartitionId(_)
        ));
    }

    let oversized = daqcore::ingest::decode::DecodedPartition {
        start_utc_ms: 1_000,
        end_utc_ms: 1_000 + daqcore::ingest::MAX_PARTITION_SPAN_MS + 1,
        frame_count: 0,
        source_file_indices: Vec::new(),
        columns: BTreeMap::new(),
    };
    let err = writer
        .write_partition("too_long", &oversized)
        .expect_err("span > 15 min must fail");
    assert!(matches!(
        err,
        daqstore::parquet::ParquetError::SpanTooLarge { .. }
    ));

    // Empty partition writes all 4 valid files and is idempotent on rewrite.
    let dir = writer
        .write_partition("empty_ok", &empty_partition)
        .expect("write empty partition");
    let dir_again = writer
        .write_partition("empty_ok", &empty_partition)
        .expect("idempotent rewrite");
    assert_eq!(dir, dir_again);

    let reader = daqstore::parquet::reader::PartitionReader::open(&dir).expect("open empty");
    assert!(reader.active_signals().is_empty());
    assert!(
        reader
            .read_signal("missing.sig", daqcore::series::LodTier::FullRes, None)
            .expect("missing signal")
            .is_empty()
    );
    assert!(
        reader
            .read_states(
                "missing.sig",
                Some(daqstore::parquet::TimeRange {
                    start_utc_ms: 200,
                    end_utc_ms: 100,
                })
            )
            .expect("inverted time range")
            .is_empty()
    );

    // Removing one file causes PartitionReader::open to fail with MissingFile.
    fs::remove_file(dir.join(daqstore::parquet::STATES_FILE)).expect("remove states.parquet");
    let err = daqstore::parquet::reader::PartitionReader::open(&dir)
        .expect_err("missing states.parquet must fail");
    assert!(matches!(
        err,
        daqstore::parquet::ParquetError::MissingFile(_)
    ));
}
