use std::fs;

const MINIMAL_SUPERDBC_V1_2: &[u8] = br#"{
  "versions": {
    "schema_version": "1.2",
    "hash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
  },
  "content_hash": "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
  "buses": {}
}"#;

#[test]
fn db_initializes_in_temp_dir_with_wal_mode() {
    let temp_dir = tempfile::tempdir().expect("create temp store dir");
    let db = daqstore::db::Db::open(temp_dir.path()).expect("open new daqstore.db");

    assert!(temp_dir.path().join(daqstore::db::DB_FILENAME).is_file());
    assert_eq!(
        db.journal_mode()
            .expect("query journal_mode")
            .to_lowercase(),
        "wal"
    );

    // Re-opening an already migrated store must succeed cleanly.
    let reopened = daqstore::db::Db::open(temp_dir.path()).expect("reopen daqstore.db");
    assert!(
        reopened
            .list_track_days()
            .expect("list track days")
            .is_empty()
    );
}

#[test]
fn crud_round_trips_for_core_metadata_tables() {
    let temp_dir = tempfile::tempdir().expect("create temp store dir");
    let db = daqstore::db::Db::open(temp_dir.path()).expect("open daqstore.db");

    db.ensure_asset("per27", "PER27", 1_700_000_000_000)
        .expect("ensure per27 asset");
    db.ensure_asset("per27", "PER27 Duplicate", 1_700_000_000_001)
        .expect("ensure_asset is idempotent");

    let mut day = daqstore::db::models::TrackDay {
        day_id: "2027-04-12-putnam".to_string(),
        date_iso: "2027-04-12".to_string(),
        title: "Putnam Shakedown".to_string(),
        default_asset_id: Some("per27".to_string()),
        notes: "Morning session".to_string(),
        updated_at_ms: 1_700_000_000_010,
    };
    db.upsert_track_day(&day).expect("insert track day");
    assert_eq!(
        db.get_track_day(&day.day_id).expect("get track day"),
        Some(day.clone())
    );

    day.notes = "Updated afternoon notes".to_string();
    day.updated_at_ms = 1_700_000_000_020;
    db.upsert_track_day(&day).expect("update track day");
    assert_eq!(
        db.list_track_days().expect("list track days"),
        vec![day.clone()]
    );

    let blob = daqstore::db::models::SuperDbcBlob {
        sha256: "a".repeat(64),
        schema_version: "1.2".to_string(),
        created_at_ms: 1_700_000_000_030,
        byte_size: 4096,
    };
    db.upsert_superdbc_blob(&blob)
        .expect("upsert superdbc blob");
    assert_eq!(
        db.get_superdbc_blob(&blob.sha256)
            .expect("get superdbc blob"),
        Some(blob.clone())
    );
    assert_eq!(
        db.list_superdbc_blobs().expect("list superdbc blobs"),
        vec![blob.clone()]
    );

    let partition = daqstore::db::models::Partition {
        partition_id: "part-0001".to_string(),
        day_id: day.day_id.clone(),
        asset_id: "per27".to_string(),
        superdbc_hash: blob.sha256.clone(),
        boot_epoch: 1,
        start_utc_ms: 1_700_000_100_000,
        end_utc_ms: 1_700_000_900_000,
        clock_slope: 1.000_001,
        clock_intercept_ms: 1_700_000_099_000.0,
        clock_confidence: daqstore::db::models::clock_confidence_as_str(
            daqcore::ingest::clock::ClockConfidence::GpsSynced,
        )
        .to_string(),
        clock_rms_ms: 2.5,
    };
    db.insert_partition(&partition).expect("insert partition");

    let fetched_partition = db
        .get_partition(&partition.partition_id)
        .expect("get partition")
        .expect("partition exists");
    assert_eq!(fetched_partition, partition);
    assert_eq!(
        fetched_partition.parsed_clock_confidence(),
        Some(daqcore::ingest::clock::ClockConfidence::GpsSynced)
    );
    assert_eq!(
        db.list_partitions_for_day(&day.day_id)
            .expect("list partitions for day"),
        vec![partition.clone()]
    );
    assert_eq!(
        db.list_partitions().expect("list all partitions"),
        vec![partition.clone()]
    );

    let raw_asset = daqstore::db::models::RawAsset {
        raw_hash: "b".repeat(64),
        partition_id: partition.partition_id.clone(),
        filename: "log-0.log".to_string(),
        kind: "sd_log".to_string(),
        byte_size: 16_384,
    };
    db.insert_raw_asset(&raw_asset).expect("insert raw asset");
    assert!(
        db.has_raw_asset(&raw_asset.raw_hash)
            .expect("has raw asset")
    );
    assert_eq!(
        db.get_raw_asset(&raw_asset.raw_hash)
            .expect("get raw asset"),
        Some(raw_asset.clone())
    );
    assert_eq!(
        db.list_raw_assets_for_partition(&partition.partition_id)
            .expect("list raw assets for partition"),
        vec![raw_asset]
    );
}

#[test]
fn enforces_primary_key_foreign_key_and_check_constraints() {
    let temp_dir = tempfile::tempdir().expect("create temp store dir");
    let db = daqstore::db::Db::open(temp_dir.path()).expect("open daqstore.db");

    // Track day referencing an unknown default_asset_id must fail FK enforcement.
    let bad_day = daqstore::db::models::TrackDay {
        day_id: "2027-04-12-bad".to_string(),
        date_iso: "2027-04-12".to_string(),
        title: "Invalid Asset".to_string(),
        default_asset_id: Some("missing-asset".to_string()),
        notes: String::new(),
        updated_at_ms: 1,
    };
    assert!(db.upsert_track_day(&bad_day).is_err());

    db.ensure_asset("per27", "PER27", 1).expect("ensure asset");
    let day = daqstore::db::models::TrackDay {
        day_id: "2027-04-12-good".to_string(),
        date_iso: "2027-04-12".to_string(),
        title: "Valid Day".to_string(),
        default_asset_id: Some("per27".to_string()),
        notes: String::new(),
        updated_at_ms: 1,
    };
    db.upsert_track_day(&day).expect("insert valid day");

    let blob = daqstore::db::models::SuperDbcBlob {
        sha256: "c".repeat(64),
        schema_version: "1.2".to_string(),
        created_at_ms: 1,
        byte_size: 128,
    };
    db.upsert_superdbc_blob(&blob).expect("insert blob");

    let base_partition = daqstore::db::models::Partition {
        partition_id: "part-fk-1".to_string(),
        day_id: day.day_id.clone(),
        asset_id: "per27".to_string(),
        superdbc_hash: blob.sha256.clone(),
        boot_epoch: 0,
        start_utc_ms: 100,
        end_utc_ms: 200,
        clock_slope: 1.0,
        clock_intercept_ms: 0.0,
        clock_confidence: daqstore::db::models::CLOCK_CONFIDENCE_MANUAL.to_string(),
        clock_rms_ms: 0.0,
    };

    // Missing day_id, asset_id, superdbc_hash, and invalid clock_confidence must all fail.
    let mut bad_day_ref = base_partition.clone();
    bad_day_ref.day_id = "missing-day".to_string();
    assert!(db.insert_partition(&bad_day_ref).is_err());

    let mut bad_asset_ref = base_partition.clone();
    bad_asset_ref.asset_id = "missing-asset".to_string();
    assert!(db.insert_partition(&bad_asset_ref).is_err());

    let mut bad_blob_ref = base_partition.clone();
    bad_blob_ref.superdbc_hash = "d".repeat(64);
    assert!(db.insert_partition(&bad_blob_ref).is_err());

    let mut bad_confidence = base_partition.clone();
    bad_confidence.clock_confidence = "Invalid".to_string();
    assert!(db.insert_partition(&bad_confidence).is_err());

    // Valid insert succeeds, duplicate PK fails.
    db.insert_partition(&base_partition)
        .expect("insert valid partition");
    assert!(db.insert_partition(&base_partition).is_err());

    // Deleting a referenced track_day must fail while partitions still point to it.
    assert!(db.delete_track_day(&day.day_id).is_err());

    // Raw asset referencing a missing partition fails FK; valid insert then duplicate PK fails.
    let mut raw_asset = daqstore::db::models::RawAsset {
        raw_hash: "e".repeat(64),
        partition_id: "missing-part".to_string(),
        filename: "log-0.log".to_string(),
        kind: "sd_log".to_string(),
        byte_size: 32,
    };
    assert!(db.insert_raw_asset(&raw_asset).is_err());

    raw_asset.partition_id = base_partition.partition_id.clone();
    db.insert_raw_asset(&raw_asset)
        .expect("insert valid raw asset");
    assert!(db.insert_raw_asset(&raw_asset).is_err());

    // Deleting a partition referenced by raw_assets must also fail.
    assert!(db.delete_partition(&base_partition.partition_id).is_err());
}

#[test]
fn superdbc_archive_is_atomic_idempotent_and_verifies_integrity() {
    let temp_dir = tempfile::tempdir().expect("create temp store dir");
    let archive = daqstore::superdbc_archive::SuperDbcArchive::new(temp_dir.path());
    let db = daqstore::db::Db::open(temp_dir.path()).expect("open daqstore.db");

    let first = archive
        .archive_bytes(MINIMAL_SUPERDBC_V1_2)
        .expect("archive valid SuperDBC");
    assert_eq!(first.schema_version, "1.2");
    assert_eq!(first.byte_size, MINIMAL_SUPERDBC_V1_2.len() as i64);
    assert!(first.path.is_file());
    assert!(archive.exists(&first.sha256).expect("check exists"));

    // Only the final <sha256>.json file should exist (no leftover temp files).
    let entries: Vec<_> = fs::read_dir(archive.dir())
        .expect("read superdbcs dir")
        .map(|entry| entry.expect("dir entry").file_name())
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].to_string_lossy(),
        format!("{}.json", first.sha256)
    );

    // Re-archiving identical bytes is idempotent.
    let second = archive
        .archive_bytes(MINIMAL_SUPERDBC_V1_2)
        .expect("re-archive identical SuperDBC");
    assert_eq!(second, first);

    // Loading verifies digest and parses back into a usable SuperDBC Database.
    assert_eq!(
        archive.load_bytes(&first.sha256).expect("load raw bytes"),
        MINIMAL_SUPERDBC_V1_2
    );
    let parsed = archive
        .load_database(&first.sha256)
        .expect("load parsed database");
    assert_eq!(parsed.schema_version(), "1.2");

    // Record archived blob in SQLite metadata registry.
    let blob_row = daqstore::db::models::SuperDbcBlob {
        sha256: first.sha256.clone(),
        schema_version: first.schema_version.clone(),
        created_at_ms: 1_700_000_000_000,
        byte_size: first.byte_size,
    };
    db.upsert_superdbc_blob(&blob_row)
        .expect("record archived blob in db");
    assert_eq!(
        db.get_superdbc_blob(&first.sha256).expect("fetch blob row"),
        Some(blob_row)
    );

    // Invalid JSON is rejected without writing anything.
    assert!(matches!(
        archive.archive_bytes(b"{not valid json"),
        Err(daqstore::superdbc_archive::ArchiveError::Parse(_))
    ));

    // Traversal or malformed digests are rejected before touching disk.
    assert!(matches!(
        archive.load_bytes("../escape"),
        Err(daqstore::superdbc_archive::ArchiveError::InvalidHash(_))
    ));
    assert!(matches!(
        archive.load_bytes(&"A".repeat(64)),
        Err(daqstore::superdbc_archive::ArchiveError::InvalidHash(_))
    ));

    // Corrupting the archived blob on disk triggers IntegrityMismatch on both load and re-archive.
    fs::write(&first.path, b"{}").expect("tamper with archived file");
    assert!(matches!(
        archive.load_bytes(&first.sha256),
        Err(daqstore::superdbc_archive::ArchiveError::IntegrityMismatch { .. })
    ));
    assert!(matches!(
        archive.archive_bytes(MINIMAL_SUPERDBC_V1_2),
        Err(daqstore::superdbc_archive::ArchiveError::IntegrityMismatch { .. })
    ));
}
