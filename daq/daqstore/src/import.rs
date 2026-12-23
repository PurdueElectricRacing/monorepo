use crate::{db, partition, superdbc_archive};
use sha2::Digest as _;
use std::collections::{BTreeMap, BTreeSet};
use std::{fmt, fs, io, path};

pub const RAW_ASSET_KIND_SD_LOG: &str = "sd_log";
const MANUAL_BOOT_GAP_MS: i64 = 1_000;

#[derive(Debug, Clone)]
pub struct ImportRequest<'a> {
    pub logs_dir: &'a path::Path,
    pub store_dir: &'a path::Path,
    pub day_id: &'a str,
    pub asset_id: &'a str,
    pub superdbc_path: &'a path::Path,
    pub manual_start_utc_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub superdbc_sha256: String,
    pub log_files_found: usize,
    pub log_files_skipped_existing: usize,
    pub log_files_ingested: usize,
    pub boot_epochs_detected: usize,
    pub partitions_written: usize,
    pub partitions_skipped_existing: usize,
    pub auto_annotations_upserted: usize,
    pub partition_ids: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("import filesystem error: {0}")]
    Io(#[from] io::Error),
    #[error("database error: {0}")]
    Db(#[from] db::DbError),
    #[error("SuperDBC archive error: {0}")]
    SuperDbcArchive(#[from] superdbc_archive::ArchiveError),
    #[error("partition write error: {0}")]
    Partition(#[from] partition::PartitionError),
    #[error("no .log files found in {}", .0.display())]
    NoLogFiles(path::PathBuf),
    #[error("unknown asset_id: {0:?}")]
    UnknownAsset(String),
    #[error("invalid UTC millisecond timestamp: {0}")]
    InvalidTimestamp(i64),
    #[error(
        "boot epoch {first_uncorrelated_boot_epoch} ({uncorrelated_epochs} of {total_epochs} epochs) has no valid GPS time; supply a manual start timestamp"
    )]
    MissingManualStartTimestamp {
        first_uncorrelated_boot_epoch: u32,
        uncorrelated_epochs: usize,
        total_epochs: usize,
    },
}

struct DiscoveredLogFile {
    file_name: String,
    raw_hash: String,
    bytes: Vec<u8>,
}

struct PlannedPartition {
    boot_epoch: u32,
    clock: daqcore::ingest::clock::ClockCorrelation,
    decoded: daqcore::ingest::decode::DecodedPartition,
}

struct PartitionPersistContext<'a> {
    database_store: &'a db::Db,
    writer: &'a partition::writer::PartitionWriter,
    request: &'a ImportRequest<'a>,
    superdbc: &'a daqcore::superdbc::database::Database,
    superdbc_sha256: &'a str,
    stitched_files: &'a [daqcore::ingest::SourceFileMeta],
    files_by_name: &'a BTreeMap<&'a str, &'a DiscoveredLogFile>,
    now_ms: i64,
}

/// Idempotently import a directory of SD `.log` files into a store directory.
pub fn import_log_dir(request: &ImportRequest<'_>) -> Result<ImportSummary, ImportError> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let database_store = db::Db::open(request.store_dir)?;
    database_store.ensure_starter_assets(now_ms)?;

    if database_store.get_asset(request.asset_id)?.is_none() {
        return Err(ImportError::UnknownAsset(request.asset_id.to_owned()));
    }

    let (archived, superdbc) = archive_and_register_superdbc(&database_store, request, now_ms)?;
    let writer = partition::writer::PartitionWriter::new(request.store_dir);
    let (pending_files, skipped_existing) =
        collect_pending_log_files(&database_store, &writer, request.logs_dir)?;

    let mut summary = ImportSummary {
        superdbc_sha256: archived.sha256.clone(),
        log_files_found: pending_files.len() + skipped_existing,
        log_files_skipped_existing: skipped_existing,
        log_files_ingested: 0,
        boot_epochs_detected: 0,
        partitions_written: 0,
        partitions_skipped_existing: 0,
        auto_annotations_upserted: 0,
        partition_ids: Vec::new(),
    };

    if pending_files.is_empty() {
        return Ok(summary);
    }

    let stitched = stitch_pending_files(&pending_files);
    summary.boot_epochs_detected = stitched.epochs.len();

    let planned_partitions =
        decode_stitched_epochs(&stitched.epochs, &superdbc, request.manual_start_utc_ms)?;
    if planned_partitions.is_empty() {
        return Ok(summary);
    }

    ensure_day_for_partitions(&database_store, request, &planned_partitions, now_ms)?;

    let files_by_name: BTreeMap<&str, &DiscoveredLogFile> = pending_files
        .iter()
        .map(|file| (file.file_name.as_str(), file))
        .collect();
    let persist_ctx = PartitionPersistContext {
        database_store: &database_store,
        writer: &writer,
        request,
        superdbc: &superdbc,
        superdbc_sha256: &archived.sha256,
        stitched_files: &stitched.files,
        files_by_name: &files_by_name,
        now_ms,
    };

    let mut ingested_file_indices = BTreeSet::new();
    for planned in planned_partitions {
        ingested_file_indices.extend(planned.decoded.source_file_indices.iter().copied());
        persist_partition(&persist_ctx, planned, &mut summary)?;
    }
    summary.log_files_ingested = ingested_file_indices.len();

    Ok(summary)
}

fn archive_and_register_superdbc(
    database_store: &db::Db,
    request: &ImportRequest<'_>,
    now_ms: i64,
) -> Result<
    (
        superdbc_archive::ArchivedSuperDbc,
        daqcore::superdbc::database::Database,
    ),
    ImportError,
> {
    let superdbc_bytes = fs::read(request.superdbc_path)?;
    let archive = superdbc_archive::SuperDbcArchive::new(request.store_dir);
    let (archived, superdbc) = archive.archive_bytes(&superdbc_bytes)?;
    database_store.upsert_superdbc_blob(&db::models::SuperDbcBlob {
        sha256: archived.sha256.clone(),
        schema_version: archived.schema_version.clone(),
        created_at_ms: now_ms,
        byte_size: archived.byte_size,
    })?;
    Ok((archived, superdbc))
}

fn collect_pending_log_files(
    database_store: &db::Db,
    writer: &partition::writer::PartitionWriter,
    logs_dir: &path::Path,
) -> Result<(Vec<DiscoveredLogFile>, usize), ImportError> {
    let discovered = discover_log_files(logs_dir)?;
    let mut pending_files = Vec::with_capacity(discovered.len());
    let mut skipped_existing = 0usize;

    for file in discovered {
        if is_raw_file_already_ingested(database_store, writer, &file.raw_hash)? {
            skipped_existing += 1;
        } else {
            pending_files.push(file);
        }
    }

    Ok((pending_files, skipped_existing))
}

fn stitch_pending_files(pending_files: &[DiscoveredLogFile]) -> daqcore::ingest::StitchedLogs {
    let inputs: Vec<daqcore::ingest::LogFileInput<'_>> = pending_files
        .iter()
        .map(|file| daqcore::ingest::LogFileInput {
            file_name: &file.file_name,
            bytes: &file.bytes,
        })
        .collect();
    daqcore::ingest::stitcher::stitch_logs(&inputs)
}

fn decode_stitched_epochs(
    epochs: &[daqcore::ingest::BootEpoch],
    superdbc: &daqcore::superdbc::database::Database,
    manual_start_utc_ms: Option<i64>,
) -> Result<Vec<PlannedPartition>, ImportError> {
    let clocks = resolve_epoch_clocks(epochs, superdbc, manual_start_utc_ms)?;
    let mut planned = Vec::new();
    for (epoch, clock) in epochs.iter().zip(clocks) {
        for decoded in daqcore::ingest::decode::decode_boot_epoch(epoch, &clock, superdbc) {
            planned.push(PlannedPartition {
                boot_epoch: epoch.boot_epoch,
                clock,
                decoded,
            });
        }
    }
    Ok(planned)
}

fn ensure_day_for_partitions(
    database_store: &db::Db,
    request: &ImportRequest<'_>,
    planned: &[PlannedPartition],
    now_ms: i64,
) -> Result<(), ImportError> {
    let earliest_utc_ms = planned
        .iter()
        .map(|part| part.decoded.start_utc_ms)
        .min()
        .unwrap_or(now_ms);
    let date_iso = format_utc_date(earliest_utc_ms)?;

    database_store.ensure_track_day(&db::models::TrackDay {
        day_id: request.day_id.to_owned(),
        date_iso,
        title: request.day_id.to_owned(),
        default_asset_id: Some(request.asset_id.to_owned()),
        notes: String::new(),
        updated_at_ms: now_ms,
    })?;
    Ok(())
}

fn persist_partition(
    ctx: &PartitionPersistContext<'_>,
    planned: PlannedPartition,
    summary: &mut ImportSummary,
) -> Result<(), ImportError> {
    let contributing_files: Vec<&DiscoveredLogFile> = planned
        .decoded
        .source_file_indices
        .iter()
        .filter_map(|&idx| ctx.stitched_files.get(idx))
        .filter_map(|meta| ctx.files_by_name.get(meta.file_name.as_str()).copied())
        .collect();

    let partition_id = compute_partition_id(
        ctx.superdbc_sha256,
        ctx.request.day_id,
        ctx.request.asset_id,
        planned.boot_epoch,
        &planned.decoded,
        &contributing_files,
    );

    let partition_dir = ctx.writer.partition_dir(&partition_id)?;
    let existed_before = partition::is_complete_partition_dir(&partition_dir);
    ctx.writer
        .write_partition(&partition_id, &planned.decoded)?;
    if existed_before {
        summary.partitions_skipped_existing += 1;
    } else {
        summary.partitions_written += 1;
    }

    ctx.database_store
        .upsert_partition(&db::models::Partition {
            partition_id: partition_id.clone(),
            day_id: ctx.request.day_id.to_owned(),
            asset_id: ctx.request.asset_id.to_owned(),
            superdbc_hash: ctx.superdbc_sha256.to_owned(),
            boot_epoch: i64::from(planned.boot_epoch),
            start_utc_ms: planned.decoded.start_utc_ms,
            end_utc_ms: planned.decoded.end_utc_ms,
            clock_slope: planned.clock.clock_slope,
            clock_intercept_ms: planned.clock.clock_intercept_ms,
            clock_confidence: planned.clock.confidence.as_str().to_owned(),
            clock_rms_ms: planned.clock.clock_rms_ms,
        })?;

    for file in contributing_files {
        let byte_size = i64::try_from(file.bytes.len()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "log file exceeds i64 byte length",
            )
        })?;
        ctx.database_store.upsert_raw_asset(&db::models::RawAsset {
            raw_hash: file.raw_hash.clone(),
            partition_id: partition_id.clone(),
            filename: file.file_name.clone(),
            kind: RAW_ASSET_KIND_SD_LOG.to_owned(),
            byte_size,
        })?;
    }

    let auto_annotations = daqcore::ingest::auto_annotate::auto_annotate_partition(
        &planned.decoded,
        ctx.superdbc,
        &partition_id,
        ctx.request.day_id,
        ctx.now_ms,
    );
    for annotation in auto_annotations {
        if ctx.database_store.upsert_auto_annotation(&annotation)? {
            summary.auto_annotations_upserted += 1;
        }
    }

    summary.partition_ids.push(partition_id);
    Ok(())
}

fn discover_log_files(logs_dir: &path::Path) -> Result<Vec<DiscoveredLogFile>, ImportError> {
    let mut paths: Vec<path::PathBuf> = fs::read_dir(logs_dir)?
        .collect::<io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("log")
        })
        .collect();
    paths.sort();

    if paths.is_empty() {
        return Err(ImportError::NoLogFiles(logs_dir.to_path_buf()));
    }

    let mut discovered = Vec::with_capacity(paths.len());
    for file_path in paths {
        let file_name = file_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("log filename is not valid UTF-8: {}", file_path.display()),
                )
            })?
            .to_owned();
        let bytes = fs::read(&file_path)?;
        let raw_hash = superdbc_archive::sha256_hex(&bytes);
        discovered.push(DiscoveredLogFile {
            file_name,
            raw_hash,
            bytes,
        });
    }

    Ok(discovered)
}

fn is_raw_file_already_ingested(
    database_store: &db::Db,
    writer: &partition::writer::PartitionWriter,
    raw_hash: &str,
) -> Result<bool, ImportError> {
    let Some(raw_asset) = database_store.get_raw_asset(raw_hash)? else {
        return Ok(false);
    };
    let dir = writer.partition_dir(&raw_asset.partition_id)?;
    Ok(partition::is_complete_partition_dir(&dir))
}

fn resolve_epoch_clocks(
    epochs: &[daqcore::ingest::BootEpoch],
    superdbc: &daqcore::superdbc::database::Database,
    manual_start_utc_ms: Option<i64>,
) -> Result<Vec<daqcore::ingest::clock::ClockCorrelation>, ImportError> {
    let gps_clocks = daqcore::ingest::clock::ClockCorrelator::correlate_epochs(epochs, superdbc);

    if manual_start_utc_ms.is_none() {
        let mut uncorrelated_epochs = 0usize;
        let mut first_uncorrelated = None;
        for (epoch, clock) in epochs.iter().zip(gps_clocks.iter()) {
            if clock.is_none() {
                first_uncorrelated.get_or_insert(epoch.boot_epoch);
                uncorrelated_epochs += 1;
            }
        }
        if let Some(first_uncorrelated_boot_epoch) = first_uncorrelated {
            return Err(ImportError::MissingManualStartTimestamp {
                first_uncorrelated_boot_epoch,
                uncorrelated_epochs,
                total_epochs: epochs.len(),
            });
        }
    }

    let mut next_manual_utc_ms = manual_start_utc_ms.unwrap_or(0);
    let mut resolved = Vec::with_capacity(epochs.len());

    for (epoch, maybe_clock) in epochs.iter().zip(gps_clocks) {
        if let Some(clock) = maybe_clock {
            resolved.push(clock);
            continue;
        }

        let first_ticks = epoch
            .frames
            .first()
            .map_or(0, |stitched| stitched.frame.ticks_ms);
        let last_ticks = epoch
            .frames
            .last()
            .map_or(first_ticks, |stitched| stitched.frame.ticks_ms);
        let clock =
            daqcore::ingest::clock::ClockCorrelation::manual(first_ticks, next_manual_utc_ms);
        let end_utc_ms = clock.ticks_to_utc_ms(last_ticks);
        // Lay out uncorrelated boots sequentially with a small gap so they never overlap.
        next_manual_utc_ms = end_utc_ms.saturating_add(MANUAL_BOOT_GAP_MS);
        resolved.push(clock);
    }

    Ok(resolved)
}

fn compute_partition_id(
    superdbc_sha256: &str,
    day_id: &str,
    asset_id: &str,
    boot_epoch: u32,
    decoded: &daqcore::ingest::decode::DecodedPartition,
    contributing_files: &[&DiscoveredLogFile],
) -> String {
    let mut hasher = sha2::Sha256::new();
    hasher.update(superdbc_sha256.as_bytes());
    hasher.update(b"\0");
    hasher.update(day_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(asset_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(boot_epoch.to_le_bytes());
    hasher.update(decoded.start_utc_ms.to_le_bytes());
    hasher.update(decoded.end_utc_ms.to_le_bytes());
    hasher.update(decoded.frame_count.to_le_bytes());
    for file in contributing_files {
        hasher.update(file.raw_hash.as_bytes());
        hasher.update(b"\0");
    }

    let digest = hasher.finalize();
    let mut id = String::with_capacity(5 + 16);
    id.push_str("part_");
    for byte in &digest[..8] {
        let _ = fmt::Write::write_fmt(&mut id, format_args!("{byte:02x}"));
    }
    id
}

fn format_utc_date(utc_ms: i64) -> Result<String, ImportError> {
    let dt = chrono::DateTime::from_timestamp_millis(utc_ms)
        .ok_or(ImportError::InvalidTimestamp(utc_ms))?;
    Ok(dt.format("%Y-%m-%d").to_string())
}
