use chrono::Datelike as _;
use std::{error, fs, io, path};

/// Walk a directory of recorded `.log` files and write correlated CSV tables to `output_dir`.
pub fn parse_logs_dir_to_tables(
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

    let (table_builder, correlated) =
        daqcore::log_parse::prepare_tables(all_parsed, database, chrono::Utc::now().year());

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
