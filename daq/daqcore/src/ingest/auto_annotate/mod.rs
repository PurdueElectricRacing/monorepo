mod faults;
mod motion;

use crate::{annotation, ingest, superdbc};

/// Generate all deterministic `source = "auto"` annotations for a partition.
/// Results sorted by start time
pub fn auto_annotate_partition(
    partition: &ingest::decode::DecodedPartition,
    database: &superdbc::database::Database,
    partition_id: &str,
    day_id: &str,
    updated_at_ms: i64,
) -> Vec<annotation::Annotation> {
    let mut annotations =
        motion::detect_partition_stints(partition, database, partition_id, day_id, updated_at_ms);
    annotations.extend(faults::detect_partition_faults(
        partition,
        database,
        partition_id,
        day_id,
        updated_at_ms,
    ));

    annotations.sort_by(|a, b| {
        a.start_utc_ms
            .cmp(&b.start_utc_ms)
            .then_with(|| a.annotation_id.cmp(&b.annotation_id))
    });

    annotations
}
