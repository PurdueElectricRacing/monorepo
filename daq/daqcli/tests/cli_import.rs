use std::{env, fs, path, process, sync};

static TEMP_COUNTER: sync::atomic::AtomicU64 = sync::atomic::AtomicU64::new(0);

struct TempDir {
    path: path::PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_COUNTER.fetch_add(1, sync::atomic::Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("daqcli_test_{label}_{}_{seq}", process::id()));
        fs::create_dir_all(&dir).unwrap();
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

fn find_checked_in_superdbc() -> path::PathBuf {
    let superdbc_dir = path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/superdbc");
    let mut matches: Vec<path::PathBuf> = fs::read_dir(&superdbc_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("superdbc_") && name.ends_with(".json"))
        })
        .collect();
    matches.sort();
    matches
        .pop()
        .expect("expected at least one superdbc_*.json artifact in artifacts/superdbc")
}

fn write_sample_log(logs_dir: &path::Path, superdbc_path: &path::Path) {
    let database = daqstore::superdbc::load(superdbc_path).unwrap();
    let sample_msg = database
        .messages()
        .find(|msg| {
            !msg.signals().is_empty()
                && !msg.name().to_ascii_lowercase().contains("gps")
                && msg.key().bus_id <= daqcore::ingest::MAX_BUS_ID
        })
        .expect("expected at least one non-GPS message with signals in SuperDBC");

    let key = sample_msg.key();
    let mut bytes = Vec::new();
    for step in 0u32..5 {
        let ticks_ms = 1_000 + step * 100;
        let payload = [step as u8, 1, 2, 3, 4, 5, 6, 7];
        let frame =
            daqcore::ingest::RawFrame::new(ticks_ms, key.identity, key.bus_id, payload).unwrap();
        bytes.extend_from_slice(&frame.ticks_ms.to_le_bytes());
        bytes.extend_from_slice(&frame.raw_can_id.to_le_bytes());
        bytes.extend_from_slice(&frame.payload);
    }

    fs::create_dir_all(logs_dir).unwrap();
    fs::write(logs_dir.join("log-0.log"), bytes).unwrap();
}

fn daqcli_cmd() -> process::Command {
    process::Command::new(env!("CARGO_BIN_EXE_daqcli"))
}

#[test]
fn import_with_rfc3339_start_utc_creates_valid_store_and_is_idempotent() {
    let temp = TempDir::new("import_rfc3339");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    let superdbc_path = find_checked_in_superdbc();
    write_sample_log(&logs_dir, &superdbc_path);

    let first = daqcli_cmd()
        .args(["import", "--logs-dir"])
        .arg(&logs_dir)
        .arg("--store")
        .arg(&store_dir)
        .args(["--day", "2026-11-10", "--asset", "per27", "--superdbc"])
        .arg(&superdbc_path)
        .args(["--start-utc", "2026-11-10T00:34:01Z"])
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "first import failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    assert!(store_dir.join(daqstore::db::DB_FILENAME).is_file());

    let db = daqstore::db::Db::open(&store_dir).unwrap();
    let blobs = db.list_superdbc_blobs().unwrap();
    assert_eq!(blobs.len(), 1);
    assert!(
        store_dir
            .join(daqstore::superdbc_archive::SUPERDBCS_DIR_NAME)
            .join(format!("{}.json", blobs[0].sha256))
            .is_file()
    );

    let partitions = db.list_partitions_for_day("2026-11-10").unwrap();
    assert_eq!(partitions.len(), 1);
    let partition_dir = store_dir
        .join(daqstore::partition::PARTITIONS_DIR_NAME)
        .join(&partitions[0].partition_id);
    assert!(daqstore::partition::is_complete_partition_dir(
        &partition_dir
    ));

    let second = daqcli_cmd()
        .args(["import", "--logs-dir"])
        .arg(&logs_dir)
        .arg("--store")
        .arg(&store_dir)
        .args(["--day", "2026-11-10", "--asset", "per27", "--superdbc"])
        .arg(&superdbc_path)
        .args(["--start-utc", "2026-11-10T00:34:01Z"])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "idempotent re-import failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(db.list_partitions_for_day("2026-11-10").unwrap().len(), 1);
}

#[test]
fn import_with_epoch_ms_start_utc_succeeds() {
    let temp = TempDir::new("import_epoch_ms");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    let superdbc_path = find_checked_in_superdbc();
    write_sample_log(&logs_dir, &superdbc_path);

    let output = daqcli_cmd()
        .args(["import", "--logs-dir"])
        .arg(&logs_dir)
        .arg("--store")
        .arg(&store_dir)
        .args(["--day", "2026-11-10", "--asset", "per27", "--superdbc"])
        .arg(&superdbc_path)
        .args(["--start-utc", "1794270841000"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "import with epoch ms failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let db = daqstore::db::Db::open(&store_dir).unwrap();
    assert_eq!(db.list_partitions_for_day("2026-11-10").unwrap().len(), 1);
}

#[test]
fn import_without_gps_or_start_utc_reports_clear_error() {
    let temp = TempDir::new("import_missing_start");
    let logs_dir = temp.path().join("logs");
    let store_dir = temp.path().join("store");
    let superdbc_path = find_checked_in_superdbc();
    write_sample_log(&logs_dir, &superdbc_path);

    let output = daqcli_cmd()
        .args(["import", "--logs-dir"])
        .arg(&logs_dir)
        .arg("--store")
        .arg(&store_dir)
        .args(["--day", "2026-11-10", "--asset", "per27", "--superdbc"])
        .arg(&superdbc_path)
        .output()
        .unwrap();
    assert!(!output.status.success());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--start-utc"),
        "expected stderr to guide user to --start-utc, got: {stderr}"
    );
}

#[test]
fn legacy_logs_dir_mode_writes_csv_tables() {
    let temp = TempDir::new("legacy_csv");
    let logs_dir = temp.path().join("logs");
    let output_dir = temp.path().join("csv_out");
    let superdbc_path = find_checked_in_superdbc();
    write_sample_log(&logs_dir, &superdbc_path);

    let output = daqcli_cmd()
        .arg("--logs-dir")
        .arg(&logs_dir)
        .arg("--output-dir")
        .arg(&output_dir)
        .args(["--prefix", "bench", "--superdbc"])
        .arg(&superdbc_path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "legacy CSV mode failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let csv_files: Vec<path::PathBuf> = fs::read_dir(&output_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("bench_") && name.ends_with(".csv"))
        })
        .collect();
    assert!(
        !csv_files.is_empty(),
        "expected at least one CSV output file"
    );
    assert!(fs::metadata(&csv_files[0]).unwrap().len() > 0);
}
