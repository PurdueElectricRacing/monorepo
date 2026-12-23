use crate::parse_non_empty;
use std::{path, process};

#[derive(clap::Args)]
pub struct ImportArgs {
    #[arg(long)]
    pub logs_dir: path::PathBuf,

    #[arg(long)]
    pub store: path::PathBuf,

    #[arg(long, value_parser = parse_non_empty)]
    pub day: String,

    #[arg(long, value_parser = parse_non_empty)]
    pub asset: String,

    #[arg(long)]
    pub superdbc: path::PathBuf,

    /// Manual UTC start time (RFC 3339 or Unix epoch milliseconds) for GPS-less logs
    #[arg(long, value_parser = parse_start_utc_ms)]
    pub start_utc: Option<i64>,
}

fn parse_start_utc_ms(raw: &str) -> Result<i64, String> {
    let trimmed = raw.trim();
    if let Ok(ms) = trimmed.parse::<i64>() {
        return chrono::DateTime::from_timestamp_millis(ms)
            .map(|_| ms)
            .ok_or_else(|| format!("out-of-range Unix epoch milliseconds: {raw:?}"));
    }

    chrono::DateTime::parse_from_rfc3339(trimmed)
        .map(|dt| dt.timestamp_millis())
        .map_err(|_| {
            format!(
                "invalid --start-utc value {raw:?}; expected RFC 3339 (e.g. 2026-11-10T00:34:01Z) or Unix epoch milliseconds"
            )
        })
}

pub fn run(args: &ImportArgs) -> process::ExitCode {
    let request = daqstore::import::ImportRequest {
        logs_dir: &args.logs_dir,
        store_dir: &args.store,
        day_id: &args.day,
        asset_id: &args.asset,
        superdbc_path: &args.superdbc,
        manual_start_utc_ms: args.start_utc,
    };

    match daqstore::import::import_log_dir(&request) {
        Ok(summary) => {
            log::info!(
                "Import complete: found={} ingested={} skipped_logs={} epochs={} partitions_written={} partitions_skipped={} auto_annotations={} superdbc={}",
                summary.log_files_found,
                summary.log_files_ingested,
                summary.log_files_skipped_existing,
                summary.boot_epochs_detected,
                summary.partitions_written,
                summary.partitions_skipped_existing,
                summary.auto_annotations_upserted,
                summary.superdbc_sha256,
            );
            process::ExitCode::SUCCESS
        }
        Err(err @ daqstore::import::ImportError::MissingManualStartTimestamp { .. }) => {
            log::error!(
                "{err}. Re-run with --start-utc <rfc3339|ms> (for example --start-utc 2026-11-10T00:34:01Z)"
            );
            process::ExitCode::FAILURE
        }
        Err(err) => {
            log::error!("import failed: {err}");
            process::ExitCode::FAILURE
        }
    }
}
