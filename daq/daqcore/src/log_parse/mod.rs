use std::{collections::HashSet, path};

pub mod consts;
pub mod correlate;
pub mod parse;
pub mod table;
use crate::superdbc;

pub fn parse_logs_to_tables(
    logs_dir: &path::Path,
    output_dir: &path::Path,
    output_prefix: &str,
    database: &superdbc::database::Database,
) -> Result<(), csv::Error> {
    let parsed = parse::parse_log_files(logs_dir, database)?;
    let chunked = parse::chunk_parsed(parsed);
    let correlated = correlate::time_correlate_chunks(chunked);

    let present_messages: HashSet<_> = correlated
        .iter()
        .flat_map(|chunk| chunk.parsed_msgs.iter())
        .map(|msg| msg.decoded.key())
        .collect();

    let mut table_builder = table::TableBuilder::default();
    table_builder.create_header_for_messages(database, &present_messages);
    table_builder.create_and_write_tables(output_dir, output_prefix, correlated)
}
