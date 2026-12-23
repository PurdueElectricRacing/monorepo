# PER DaqCLI

DaqCLI is a command-line companion to DaqApp for offline DAQ log ingestion and out CSV conversion.

## Import into a daqstore

Use `daqcli import` to idempotently ingest recorded `.log` files into a partitioned
`daqstore` directory (SQLite metadata + 4-file Zstd Parquet partitions + archived SuperDBC):

```bash
cargo run -p daqcli -- import \
    --logs-dir <dir with .log files> \
    --store <store directory> \
    --day <day_id> \
    --asset <asset_id> \
    --superdbc <path to superdbc_*.json> \
    [--start-utc <rfc3339|ms>]
```

### Options

- `--logs-dir` (required) - directory containing the raw `.log` files
- `--store` (required) - target `daqstore` directory
- `--day` (required) - track day identifier (for example `2026-11-10`)
- `--asset` (required) - registered asset identifier in `daqstore` (for example `per27`)
- `--superdbc` (required) - SuperDBC JSON artifact containing the bus definitions
- `--start-utc` (optional) - manual UTC start timestamp for GPS-less captures, formatted as RFC 3339 (for example `2026-11-10T00:34:01Z`) or Unix epoch milliseconds

## Manage assets in a daqstore

Use `daqcli asset` to create, inspect, list, soft-delete, or configure sparse parameters on assets in a `daqstore` directory (required before importing into a fresh store):

```bash
# Create or update an asset
cargo run -p daqcli -- asset set --store <store directory> --id per27 --name PER27 --description "PER27 race car"

# Set or remove sparse parameters
cargo run -p daqcli -- asset set-param --store <store directory> --id per27 --key mass_kg --value 230 --unit kg
cargo run -p daqcli -- asset rm-param --store <store directory> --id per27 --key mass_kg

# Inspect, list, or soft-delete
cargo run -p daqcli -- asset get --store <store directory> --id per27
cargo run -p daqcli -- asset list --store <store directory> [--include-deleted]
cargo run -p daqcli -- asset delete --store <store directory> --id per27
```

## Parse to out CSV

Top-level flags continue to run the legacy `daqcore::log_parse` CSV table pipeline:

Runs the same `daqcore::log_parse` pipeline as daqapp's Log Parser
(`.log` are parsed and time correlated into out CSV tables).

```bash
cargo run -p daqcli -- \
    --logs-dir <dir with .log files> \
    --output-dir <dir for CSV output> \
    --superdbc <path to superdbc_*.json>
```

### Options

- `--logs-dir` (required) - directory containing the raw `.log` files
- `--output-dir` (required) - directory to write CSV tables into
- `--superdbc` (required) - SuperDBC JSON artifact containing the bus definitions
- `--prefix` - output filename prefix (default: `out`)
