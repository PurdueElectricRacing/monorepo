CREATE TABLE assets (
    asset_id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    updated_at_ms BIGINT NOT NULL,
    deleted BOOLEAN NOT NULL DEFAULT 0
);

CREATE TABLE asset_params (
    asset_id TEXT NOT NULL REFERENCES assets(asset_id) ON DELETE CASCADE,
    param_key TEXT NOT NULL,
    value DOUBLE NOT NULL,
    unit TEXT NOT NULL,
    PRIMARY KEY (asset_id, param_key)
);

CREATE TABLE track_days (
    day_id TEXT NOT NULL PRIMARY KEY,
    date_iso TEXT NOT NULL,
    title TEXT NOT NULL,
    default_asset_id TEXT REFERENCES assets(asset_id),
    notes TEXT NOT NULL DEFAULT '',
    updated_at_ms BIGINT NOT NULL
);

CREATE TABLE superdbc_blobs (
    sha256 TEXT NOT NULL PRIMARY KEY,
    schema_version TEXT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    byte_size BIGINT NOT NULL
);

CREATE TABLE partitions (
    partition_id TEXT NOT NULL PRIMARY KEY,
    day_id TEXT NOT NULL REFERENCES track_days(day_id),
    asset_id TEXT NOT NULL REFERENCES assets(asset_id),
    superdbc_hash TEXT NOT NULL REFERENCES superdbc_blobs(sha256),
    boot_epoch BIGINT NOT NULL,
    start_utc_ms BIGINT NOT NULL,
    end_utc_ms BIGINT NOT NULL,
    clock_slope DOUBLE NOT NULL,
    clock_intercept_ms DOUBLE NOT NULL,
    clock_confidence TEXT NOT NULL CHECK (clock_confidence IN ('GpsSynced', 'Manual')),
    clock_rms_ms DOUBLE NOT NULL
);

CREATE INDEX idx_partitions_day_time ON partitions (day_id, start_utc_ms);

CREATE TABLE raw_assets (
    raw_hash TEXT NOT NULL PRIMARY KEY,
    partition_id TEXT NOT NULL REFERENCES partitions(partition_id),
    filename TEXT NOT NULL,
    kind TEXT NOT NULL,
    byte_size BIGINT NOT NULL
);

CREATE INDEX idx_raw_assets_partition ON raw_assets (partition_id);

CREATE TABLE derived_signals (
    formula_id TEXT NOT NULL PRIMARY KEY,
    display_name TEXT NOT NULL,
    category TEXT NOT NULL,
    expression TEXT NOT NULL,
    unit TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    updated_at_ms BIGINT NOT NULL,
    deleted BOOLEAN NOT NULL DEFAULT 0
);

CREATE TABLE annotations (
    annotation_id TEXT NOT NULL PRIMARY KEY,
    day_id TEXT NOT NULL REFERENCES track_days(day_id),
    start_utc_ms BIGINT NOT NULL,
    end_utc_ms BIGINT,
    source TEXT NOT NULL CHECK (source IN ('auto', 'manual')),
    category TEXT NOT NULL,
    priority TEXT,
    label TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    updated_at_ms BIGINT NOT NULL,
    deleted BOOLEAN NOT NULL DEFAULT 0
);

CREATE INDEX idx_annotations_day_time ON annotations (day_id, start_utc_ms);
