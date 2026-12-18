use chrono::Datelike as _;
use clap::Parser as _;
use std::{collections::HashSet, error, fs, io, path, process};

#[derive(clap::Parser)]
#[command(name = "daqcli", about = "Parse DAQ logs into CSV tables")]
struct Cli {
    #[arg(long)]
    logs_dir: path::PathBuf,
    #[arg(long)]
    output_dir: path::PathBuf,
    #[arg(long, default_value = "out")]
    prefix: String,
    #[arg(long)]
    superdbc: path::PathBuf,
}

fn parse_logs_dir_to_tables(
    logs_dir: &path::Path,
    output_dir: &path::Path,
    output_prefix: &str,
    database: &daqcore::superdbc::database::Database,
) -> Result<(), Box<dyn error::Error>> {
    let entries = fs::read_dir(logs_dir)?;
    let mut file_paths = entries
        .collect::<io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("log")
        })
        .collect::<Vec<_>>();
    file_paths.sort();

    let mut all_parsed = Vec::new();
    for path in file_paths {
        log::info!("Parsing log file: {}", path.display());
        let bytes = fs::read(&path)?;
        let label = path.display().to_string();
        all_parsed.extend(daqcore::log_parse::parse::parse_log_bytes(
            &bytes, &label, database,
        ));
    }

    let chunked = daqcore::log_parse::parse::chunk_parsed(all_parsed);
    let correlated =
        daqcore::log_parse::correlate::time_correlate_chunks(chunked, chrono::Utc::now().year());

    let present_messages: HashSet<_> = correlated
        .iter()
        .flat_map(|chunk| chunk.parsed_msgs.iter())
        .map(|msg| msg.decoded.key())
        .collect();

    let mut table_builder = daqcore::log_parse::table::TableBuilder::default();
    table_builder.create_header_for_messages(database, &present_messages);

    fs::create_dir_all(output_dir)?;
    for (chunk_idx, chunk) in correlated.iter().enumerate() {
        let filename = daqcore::log_parse::table::TableBuilder::chunk_filename(
            output_prefix,
            chunk_idx,
            chunk,
        );
        let out_file = output_dir.join(filename);
        let file = fs::File::create(&out_file)?;
        table_builder.write_chunk_table(io::BufWriter::new(file), chunk)?;
        log::info!("Wrote chunk {} to CSV ({})", chunk_idx, out_file.display());
    }

    Ok(())
}

fn main() -> process::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();

    let json = match fs::read_to_string(&cli.superdbc) {
        Ok(json) => json,
        Err(error) => {
            log::error!(
                "SuperDBC load failed ({}): cannot read SuperDBC: {error}",
                cli.superdbc.display()
            );
            return process::ExitCode::FAILURE;
        }
    };
    let database = match daqcore::superdbc::database::Database::from_json(&json) {
        Ok(database) => database,
        Err(error) => {
            log::error!("SuperDBC load failed ({}): {error}", cli.superdbc.display());
            return process::ExitCode::FAILURE;
        }
    };

    match parse_logs_dir_to_tables(&cli.logs_dir, &cli.output_dir, &cli.prefix, &database) {
        Ok(()) => process::ExitCode::SUCCESS,
        Err(e) => {
            log::error!("log parsing failed: {e}");
            process::ExitCode::FAILURE
        }
    }
}
