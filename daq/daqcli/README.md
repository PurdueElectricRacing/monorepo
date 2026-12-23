# PER DaqCLI

DaqCLI is a headless command-line companion to DaqApp for offline DAQ log ingestion
and CSV conversion, which is handy for scripts, batch jobs, and CI.

SuperDBC artifacts are firmware build outputs found in `monorepo/artifacts/superdbc`.

## Import into `daqstore`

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
- `--asset` (required) - asset identifier (starter assets: `per27`, `thermals_bench`, `hitl_rack`)
- `--superdbc` (required) - SuperDBC JSON artifact containing the bus definitions
- `--start-utc` (optional) - manual UTC start timestamp for GPS-less captures, formatted as RFC 3339 (for example `2026-11-10T00:34:01Z`) or Unix epoch milliseconds

## Legacy CSV Mode

Top-level flags continue to run the legacy `daqcore::log_parse` CSV table pipeline:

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

Set `RUST_LOG` to control log verbosity (for example `RUST_LOG=debug`).
Defaults to `info`.
