use std::{env, fs, path, process, sync};

static NEXT_TEST_DIR_ID: sync::atomic::AtomicU64 = sync::atomic::AtomicU64::new(0);

struct TempDir {
    path: path::PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let seq = NEXT_TEST_DIR_ID.fetch_add(1, sync::atomic::Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("daqstore_{prefix}_{}_{seq}", process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }

    fn path(&self) -> &path::Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn repo_root() -> path::PathBuf {
    path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn superdbc_fixture_path() -> path::PathBuf {
    repo_root().join("artifacts/superdbc/superdbc_1cd3518.json")
}

fn encode_raw_frames(frames: &[daqcore::ingest::RawFrame]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(frames.len() * 16);
    for frame in frames {
        bytes.extend_from_slice(&frame.ticks_ms.to_le_bytes());
        bytes.extend_from_slice(&frame.raw_can_id.to_le_bytes());
        bytes.extend_from_slice(&frame.payload);
    }
    bytes
}

#[test]
fn imports_real_logs_idempotently_and_preserves_manual_annotations() {
    let temp = TempDir::new("real_import");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    fs::create_dir_all(&logs_dir).expect("create logs dir");

    let source_logs_dir = repo_root().join("daq/daqapp/logs");
    let fixture_files = [
        "log-2026-11-10--21-15-39.log",
        "log-2026-11-10--21-19-53.log",
        "log-2026-11-10--21-22-04.log",
    ];
    for file_name in fixture_files {
        fs::copy(source_logs_dir.join(file_name), logs_dir.join(file_name))
            .expect("copy fixture log");
    }

    let superdbc_path = superdbc_fixture_path();
    let day_id = "2026-11-10-bench";

    let missing_ts = daqstore::import::import_log_dir(&daqstore::import::ImportRequest {
        logs_dir: &logs_dir,
        store_dir: &store_dir,
        day_id,
        asset_id: "per27",
        superdbc_path: &superdbc_path,
        manual_start_utc_ms: None,
    });
    assert!(matches!(
        missing_ts,
        Err(daqstore::import::ImportError::MissingManualStartTimestamp { .. })
    ));

    let manual_start_utc_ms = 1_794_345_339_000;
    let first = daqstore::import::import_log_dir(&daqstore::import::ImportRequest {
        logs_dir: &logs_dir,
        store_dir: &store_dir,
        day_id,
        asset_id: "per27",
        superdbc_path: &superdbc_path,
        manual_start_utc_ms: Some(manual_start_utc_ms),
    })
    .expect("first import succeeds");

    assert_eq!(first.log_files_found, fixture_files.len());
    assert_eq!(first.log_files_skipped_existing, 0);
    assert_eq!(first.log_files_ingested, fixture_files.len());
    assert!(first.partitions_written >= 1);
    assert_eq!(first.partitions_skipped_existing, 0);
    assert_eq!(first.partition_ids.len(), first.partitions_written);

    let db = daqstore::db::Db::open(&store_dir).expect("open store db");
    for starter_id in ["per27", "thermals_bench", "hitl_rack"] {
        assert!(
            db.get_asset(starter_id).expect("query asset").is_some(),
            "starter asset {starter_id} must exist"
        );
    }

    assert!(
        db.get_superdbc_blob(&first.superdbc_sha256)
            .expect("query superdbc blob")
            .is_some()
    );
    let archive = daqstore::superdbc_archive::SuperDbcArchive::new(&store_dir);
    assert!(
        archive
            .blob_path(&first.superdbc_sha256)
            .expect("blob path")
            .is_file()
    );

    let partitions_after_first = db.list_partitions_for_day(day_id).expect("list partitions");
    assert_eq!(partitions_after_first.len(), first.partitions_written);

    let writer = daqstore::partition::writer::PartitionWriter::new(&store_dir);
    for partition in &partitions_after_first {
        assert_eq!(partition.asset_id, "per27");
        assert_eq!(partition.superdbc_hash, first.superdbc_sha256);
        assert_eq!(
            partition.parsed_clock_confidence(),
            Some(daqcore::ingest::clock::ClockConfidence::Manual)
        );
        let dir = writer
            .partition_dir(&partition.partition_id)
            .expect("partition dir");
        for file_name in daqstore::partition::PARTITION_FILES {
            assert!(dir.join(file_name).is_file(), "missing {file_name}");
        }
        assert!(
            !dir.join("manifest.json").exists(),
            "manifest.json must not exist in partition directory"
        );
    }

    let manual_annotation = daqstore::db::models::Annotation {
        annotation_id: "manual-note-1".to_owned(),
        day_id: day_id.to_owned(),
        start_utc_ms: manual_start_utc_ms + 500,
        end_utc_ms: None,
        source: daqcore::annotation::AnnotationSource::Manual
            .as_str()
            .to_owned(),
        category: "note".to_owned(),
        severity: None,
        label: "Engineer observation".to_owned(),
        notes: "Preserve across re-import".to_owned(),
        updated_at_ms: manual_start_utc_ms + 1_000,
        deleted: false,
    };
    db.upsert_annotation(&manual_annotation)
        .expect("insert manual annotation");

    // Verify auto-annotation upsert refuses to overwrite an existing manual row even on ID collision.
    let colliding_auto = daqcore::annotation::Annotation {
        annotation_id: manual_annotation.annotation_id.clone(),
        day_id: day_id.to_owned(),
        start_utc_ms: manual_start_utc_ms + 999,
        end_utc_ms: Some(manual_start_utc_ms + 2_000),
        source: daqcore::annotation::AnnotationSource::Auto,
        category: daqcore::annotation::CATEGORY_FAULT.to_owned(),
        severity: Some(daqcore::superdbc::message::FaultPriority::Error),
        label: "Should not overwrite".to_owned(),
        notes: String::new(),
        updated_at_ms: manual_start_utc_ms + 3_000,
        deleted: false,
    };
    assert!(
        !db.upsert_auto_annotation(&colliding_auto)
            .expect("auto upsert guard")
    );

    let second = daqstore::import::import_log_dir(&daqstore::import::ImportRequest {
        logs_dir: &logs_dir,
        store_dir: &store_dir,
        day_id,
        asset_id: "per27",
        superdbc_path: &superdbc_path,
        manual_start_utc_ms: Some(manual_start_utc_ms),
    })
    .expect("re-import succeeds");

    assert_eq!(second.log_files_found, fixture_files.len());
    assert_eq!(second.log_files_skipped_existing, fixture_files.len());
    assert_eq!(second.log_files_ingested, 0);
    assert_eq!(second.partitions_written, 0);

    let partitions_after_second = db.list_partitions_for_day(day_id).expect("list partitions");
    assert_eq!(partitions_after_second, partitions_after_first);

    let annotations = db
        .list_annotations_for_day(day_id)
        .expect("list annotations");
    let preserved = annotations
        .iter()
        .find(|ann| ann.annotation_id == manual_annotation.annotation_id)
        .expect("manual annotation must still exist");
    assert_eq!(preserved, &manual_annotation);
}

#[test]
fn correlates_gps_frames_without_manual_timestamp() {
    let temp = TempDir::new("gps_import");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    fs::create_dir_all(&logs_dir).expect("create logs dir");

    let superdbc_path = superdbc_fixture_path();
    let database = daqstore::superdbc::load(&superdbc_path).expect("load superdbc");
    let gps_msg = database
        .message_by_name("gps_time")
        .expect("gps_time message in superdbc");

    let mut frames = Vec::new();
    for second in 0..5u32 {
        let encoded = gps_msg
            .encode(&[
                ("year", 26.0),
                ("month", 11.0),
                ("day", 10.0),
                ("hour", 15.0),
                ("minute", 30.0),
                ("second", f64::from(second)),
                ("millisecond", 0.0),
            ])
            .expect("encode gps_time");
        let mut payload = [0u8; 8];
        payload[..encoded.len()].copy_from_slice(&encoded);
        let key = gps_msg.key();
        frames.push(
            daqcore::ingest::RawFrame::new(
                1_000 + second * 1_000,
                key.identity,
                key.bus_id,
                payload,
            )
            .expect("build raw frame"),
        );
    }

    fs::write(logs_dir.join("log-0.log"), encode_raw_frames(&frames)).expect("write synthetic log");

    let summary = daqstore::import::import_log_dir(&daqstore::import::ImportRequest {
        logs_dir: &logs_dir,
        store_dir: &store_dir,
        day_id: "2026-11-10-gps",
        asset_id: "thermals_bench",
        superdbc_path: &superdbc_path,
        manual_start_utc_ms: None,
    })
    .expect("gps import succeeds without manual start timestamp");

    assert_eq!(summary.partitions_written, 1);

    let db = daqstore::db::Db::open(&store_dir).expect("open db");
    let partitions = db
        .list_partitions_for_day("2026-11-10-gps")
        .expect("list partitions");
    assert_eq!(partitions.len(), 1);
    assert_eq!(partitions[0].asset_id, "thermals_bench");
    assert_eq!(
        partitions[0].parsed_clock_confidence(),
        Some(daqcore::ingest::clock::ClockConfidence::GpsSynced)
    );
}

#[test]
fn lays_out_multiple_uncorrelated_boots_sequentially() {
    let temp = TempDir::new("multi_boot");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    fs::create_dir_all(&logs_dir).expect("create logs dir");

    let superdbc_path = superdbc_fixture_path();
    let database = daqstore::superdbc::load(&superdbc_path).expect("load superdbc");
    let sample_msg = database
        .messages()
        .find(|msg| msg.name() != "gps_time")
        .expect("non-gps message in superdbc");
    let key = sample_msg.key();

    // Two boots in log-0.log separated by a ticks_ms reset.
    let frames = vec![
        daqcore::ingest::RawFrame::new(1_000, key.identity, key.bus_id, [0; 8]).unwrap(),
        daqcore::ingest::RawFrame::new(6_000, key.identity, key.bus_id, [0; 8]).unwrap(),
        daqcore::ingest::RawFrame::new(500, key.identity, key.bus_id, [0; 8]).unwrap(),
        daqcore::ingest::RawFrame::new(3_500, key.identity, key.bus_id, [0; 8]).unwrap(),
    ];
    fs::write(logs_dir.join("log-0.log"), encode_raw_frames(&frames)).expect("write log-0");

    let start_utc_ms = 1_794_350_000_000;
    let summary = daqstore::import::import_log_dir(&daqstore::import::ImportRequest {
        logs_dir: &logs_dir,
        store_dir: &store_dir,
        day_id: "2026-11-10-hitl",
        asset_id: "hitl_rack",
        superdbc_path: &superdbc_path,
        manual_start_utc_ms: Some(start_utc_ms),
    })
    .expect("multi-boot manual import succeeds");

    assert_eq!(summary.boot_epochs_detected, 2);
    assert_eq!(summary.partitions_written, 2);

    let db = daqstore::db::Db::open(&store_dir).expect("open db");
    let partitions = db
        .list_partitions_for_day("2026-11-10-hitl")
        .expect("list partitions");
    assert_eq!(partitions.len(), 2);
    assert_eq!(partitions[0].start_utc_ms, start_utc_ms);
    assert_eq!(partitions[0].end_utc_ms, start_utc_ms + 5_000);
    assert!(partitions[1].start_utc_ms > partitions[0].end_utc_ms);
    assert_eq!(partitions[1].end_utc_ms - partitions[1].start_utc_ms, 3_000);
}
