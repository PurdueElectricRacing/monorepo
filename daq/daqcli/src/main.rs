use clap::Parser as _;
use std::{path, process};

#[derive(Debug, clap::Parser)]
#[command(
    name = "daqcli",
    about = "Import DAQ logs into daqstore or parse legacy CSV tables",
    args_conflicts_with_subcommands = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[arg(long, requires_all = ["output_dir", "superdbc"])]
    logs_dir: Option<path::PathBuf>,

    #[arg(long, requires_all = ["logs_dir", "superdbc"])]
    output_dir: Option<path::PathBuf>,

    #[arg(long, default_value = "out")]
    prefix: String,

    #[arg(long, requires_all = ["logs_dir", "output_dir"])]
    superdbc: Option<path::PathBuf>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Import recorded .log files into a partitioned daqstore directory
    Import(ImportArgs),
}

#[derive(Debug, clap::Args)]
struct ImportArgs {
    #[arg(long)]
    logs_dir: path::PathBuf,

    #[arg(long)]
    store: path::PathBuf,

    #[arg(long)]
    day: String,

    #[arg(long)]
    asset: String,

    #[arg(long)]
    superdbc: path::PathBuf,

    /// Manual UTC start time (RFC 3339 or Unix epoch milliseconds) for GPS-less logs
    #[arg(long, value_parser = parse_start_utc_ms)]
    start_utc: Option<i64>,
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

fn run_import(args: &ImportArgs) -> process::ExitCode {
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

fn run_legacy_csv(
    logs_dir: &path::Path,
    output_dir: &path::Path,
    prefix: &str,
    superdbc_path: &path::Path,
) -> process::ExitCode {
    let database = match daqstore::superdbc::load(superdbc_path) {
        Ok(database) => database,
        Err(error) => {
            log::error!(
                "SuperDBC load failed ({}): {error}",
                superdbc_path.display()
            );
            return process::ExitCode::FAILURE;
        }
    };

    match daqstore::log_parse::parse_logs_dir_to_tables(logs_dir, output_dir, prefix, &database) {
        Ok(()) => process::ExitCode::SUCCESS,
        Err(e) => {
            log::error!("log parsing failed: {e}");
            process::ExitCode::FAILURE
        }
    }
}

fn main() -> process::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();

    if let Some(command) = cli.command {
        return match command {
            Command::Import(args) => run_import(&args),
        };
    }

    let (Some(logs_dir), Some(output_dir), Some(superdbc)) =
        (cli.logs_dir, cli.output_dir, cli.superdbc)
    else {
        log::error!("missing required arguments; run with --help for usage");
        return process::ExitCode::FAILURE;
    };

    run_legacy_csv(&logs_dir, &output_dir, &cli.prefix, &superdbc)
}

#[cfg(test)]
mod tests {
    use crate::{Cli, Command, parse_start_utc_ms};
    use clap::Parser as _;
    use std::path;

    #[test]
    fn parses_start_utc_rfc3339_and_epoch_ms() {
        let rfc_ms = parse_start_utc_ms("2026-11-10T00:34:01Z").unwrap();
        assert_eq!(rfc_ms, 1_794_270_841_000);

        let offset_ms = parse_start_utc_ms("2026-11-09T19:34:01-05:00").unwrap();
        assert_eq!(offset_ms, rfc_ms);

        let raw_ms = parse_start_utc_ms("1794270841000").unwrap();
        assert_eq!(raw_ms, rfc_ms);

        assert!(parse_start_utc_ms("not-a-timestamp").is_err());
        assert!(parse_start_utc_ms("999999999999999999").is_err());
    }

    #[test]
    fn parses_import_subcommand_arguments() {
        let cli = Cli::try_parse_from([
            "daqcli",
            "import",
            "--logs-dir",
            "/tmp/logs",
            "--store",
            "/tmp/store",
            "--day",
            "2026-11-10",
            "--asset",
            "per27",
            "--superdbc",
            "/tmp/superdbc.json",
            "--start-utc",
            "2026-11-10T00:34:01Z",
        ])
        .unwrap();

        match cli.command {
            Some(Command::Import(args)) => {
                assert_eq!(args.logs_dir, path::PathBuf::from("/tmp/logs"));
                assert_eq!(args.store, path::PathBuf::from("/tmp/store"));
                assert_eq!(args.day, "2026-11-10");
                assert_eq!(args.asset, "per27");
                assert_eq!(args.superdbc, path::PathBuf::from("/tmp/superdbc.json"));
                assert_eq!(args.start_utc, Some(1_794_270_841_000));
            }
            None => panic!("expected import subcommand"),
        }
    }

    #[test]
    fn preserves_legacy_logs_dir_arguments() {
        let cli = Cli::try_parse_from([
            "daqcli",
            "--logs-dir",
            "/tmp/logs",
            "--output-dir",
            "/tmp/out",
            "--prefix",
            "run1",
            "--superdbc",
            "/tmp/superdbc.json",
        ])
        .unwrap();

        assert!(cli.command.is_none());
        assert_eq!(cli.logs_dir, Some(path::PathBuf::from("/tmp/logs")));
        assert_eq!(cli.output_dir, Some(path::PathBuf::from("/tmp/out")));
        assert_eq!(cli.prefix, "run1");
        assert_eq!(
            cli.superdbc,
            Some(path::PathBuf::from("/tmp/superdbc.json"))
        );
    }

    #[test]
    fn rejects_mixed_legacy_and_subcommand_arguments() {
        let result = Cli::try_parse_from([
            "daqcli",
            "--logs-dir",
            "/tmp/logs",
            "import",
            "--logs-dir",
            "/tmp/logs",
            "--store",
            "/tmp/store",
            "--day",
            "2026-11-10",
            "--asset",
            "per27",
            "--superdbc",
            "/tmp/superdbc.json",
        ]);
        assert!(result.is_err());
    }

    #[test]
    fn rejects_empty_invocation() {
        assert!(Cli::try_parse_from(["daqcli"]).is_err());
    }
}
