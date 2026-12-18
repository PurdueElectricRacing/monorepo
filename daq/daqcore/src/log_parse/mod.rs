use crate::superdbc;
use std::collections::HashSet;

pub mod consts;
pub mod correlate;
pub mod parse;
pub mod table;

/// Chunk, time-correlate, and build a [`table::TableBuilder`] header for decoded log messages.
pub fn prepare_tables(
    parsed: Vec<parse::ParsedMessage>,
    database: &superdbc::database::Database,
    reference_year: i32,
) -> (table::TableBuilder, Vec<correlate::CorrelationChunkResult>) {
    let chunked = parse::chunk_parsed(parsed);
    let correlated = correlate::time_correlate_chunks(chunked, reference_year);

    let present_messages: HashSet<_> = correlated
        .iter()
        .flat_map(|chunk| chunk.parsed_msgs.iter())
        .map(|msg| msg.decoded.key())
        .collect();

    let mut table_builder = table::TableBuilder::default();
    table_builder.create_header_for_messages(database, &present_messages);

    (table_builder, correlated)
}
