# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - Portable CAN domain types, SuperDBC decoding/encoding, and recorded `.log` parsing
- `daqlive` - Native hardware CAN runtime: drivers , CAN Thread, local logger, bus load, bootloader, and HIL engine
- `daqstore` - Native host storage, SuperDBC file loading, and recorded `.log` table conversion
- `daqapp` - Desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- `daqcli` - Headless CLI for recorded `.log` parsing and export
- `daqcloud` - Axum HTTP backend service over `daqstore`
