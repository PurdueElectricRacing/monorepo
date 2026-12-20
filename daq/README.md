# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - Portable (`wasm32`-ready) telemetry domain types and pure in-RAM processing
  - CAN frame/time primitives, SuperDBC decoding/encoding, and canonical signal lookups
  - `SignalSeries` wire DTOs (`postcard`) and sparse `Asset` definitions
  - `.log` boot-epoch stitching (`ingest::stitcher`) and 3-tier clock correlation (`ingest::clock`)
  - Legacy `.log` CSV table formatting (`log_parse`)
- `daqlive` - Native hardware CAN runtime
  - Bus drivers (`CANnector` USB, `slcan`, UDP, loopback, simulated) and single-owner CAN thread
  - Raw 1-minute `.log` logger, bus load tracking, firmware bootloader, and HIL engine
- `daqstore` - Native host storage and file I/O
  - SQLite/Diesel database layer, SuperDBC file loading, and recorded `.log` CSV table conversion
- `daqviewer` - Portable `egui` telemetry viewer UI shared by `daqapp` and `daqweb`
- `daqapp` - Native desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- `daqweb` - Browser WASM shell hosting `daqviewer` via `eframe`
- `daqcli` - Headless CLI for recorded `.log` parsing and CSV export
- `daqcloud` - Axum HTTP backend service over `daqstore`
