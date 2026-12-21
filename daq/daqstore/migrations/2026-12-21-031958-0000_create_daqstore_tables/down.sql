-- drop in reverse foreign key dependency order
DROP INDEX idx_annotations_day_time;
DROP TABLE annotations;
DROP TABLE derived_signals;
DROP INDEX idx_raw_assets_partition;
DROP TABLE raw_assets;
DROP INDEX idx_partitions_day_time;
DROP TABLE partitions;
DROP TABLE superdbc_blobs;
DROP TABLE track_days;
DROP TABLE asset_params;
DROP TABLE assets;
