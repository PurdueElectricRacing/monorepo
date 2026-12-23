# DAQ Data Path

![DAQ data path](daq_data_path.drawio.png)

## On-Disk `daqstore` Layout

A `daqstore` directory is self-contained and organized into three parts:

```text
<store_dir>/
├── daqstore.db                     # SQLite metadata DB
├── superdbcs/
│   └── <sha256>.json               # Content-addressed SuperDBC JSON blobs
└── partitions/
    └── <partition_id>/             # Immutable 4-file Zstd Parquet directory (part_<16 hex>)
        ├── full_res.parquet        # Native collection rate
        ├── overview_10hz.parquet   # 100 ms min/max/mean/count buckets
        ├── overview_1hz.parquet    # 1000 ms min/max/mean/count buckets
        └── states.parquet          # RLE intervals for discrete / enum / fault signals
```

### SQLite (`daqstore.db`)

| Table | Primary Key | Foreign Keys | Purpose |
| --- | --- | --- | --- |
| `assets` | `asset_id` | — | Registered vehicles / test benches (`name`, `description`, `updated_at_ms`, `deleted`). |
| `asset_params` | `(asset_id, param_key)` | `asset_id -> assets(asset_id)` (`ON DELETE CASCADE`) | Key-value numeric asset parameters with units. |
| `track_days` | `day_id` | `default_asset_id -> assets(asset_id)` | Track day metadata (`date_iso`, `title`, `default_asset_id`, `notes`, `updated_at_ms`). |
| `superdbc_blobs` | `sha256` | — | Catalog of archived SuperDBC files (`schema_version`, `created_at_ms`, `byte_size`). |
| `partitions` | `partition_id` | `day_id -> track_days(day_id)`, `asset_id -> assets(asset_id)`, `superdbc_hash -> superdbc_blobs(sha256)` | Time-bounded partition metadata (`day_id`, `asset_id`, `superdbc_hash`, `boot_epoch`, `start_utc_ms`, `end_utc_ms`, `clock_slope`, `clock_intercept_ms`, `clock_confidence` in `('GpsSynced', 'Manual')`, `clock_rms_ms`). Indexed on `(day_id, start_utc_ms)`. |
| `raw_assets` | `raw_hash` | `partition_id -> partitions(partition_id)` | Provenance and deduplication index mapping SHA-256 of each ingested raw `.log` file to its `partition_id`, `filename`, `kind` (`"sd_log"`), and `byte_size`. Indexed on `(partition_id)`. |
| `derived_signals` | `formula_id` | — | Stored derived-signal definitions (`display_name`, `category`, `expression`, `unit`, `description`, `updated_at_ms`, `deleted`). |
| `annotations` | `annotation_id` | `day_id -> track_days(day_id)` | Point (`end_utc_ms IS NULL`) or interval markers (`day_id`, `start_utc_ms`, `end_utc_ms`, `source` in `('auto', 'manual')`, `category`, `priority`, `label`, `notes`, `updated_at_ms`, `deleted`). Indexed on `(day_id, start_utc_ms)`. |
