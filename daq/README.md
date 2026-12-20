# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - Portable CAN domain types, SuperDBC decoding/encoding and canonical lookups, `SignalSeries` wire DTOs, sparse `Asset` definitions, `.log` boot stitching and 3-tier clock correlation, and recorded `.log` parsing
- `daqlive` - Native hardware CAN runtime: drivers, CAN thread, local logger, bus load, bootloader, and HIL engine
- `daqstore` - Native host storage, SuperDBC file loading, and recorded `.log` table conversion
- `daqviewer` - Portable `egui` telemetry viewer UI shared by `daqapp` and `daqweb`
- `daqapp` - Desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- `daqweb` - Browser WASM shell hosting `daqviewer` via `eframe`
- `daqcli` - Headless CLI for recorded `.log` parsing and export
- `daqcloud` - Axum HTTP backend service over `daqstore`
