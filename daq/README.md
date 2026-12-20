# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - Portable telemetry logic shared across native and web builds
  - CAN frame/time representations, SuperDBC decoding/encoding, and canonical signal lookups
  - Time-series transfer formats and sparse vehicle/testbench asset definitions
  - Raw log boot-session stitching and multi-tier clock correlation
  - Legacy log-to-CSV table conversion
- `daqlive` - Native hardware CAN runtime
  - USB, serial, UDP, loopback, and simulated bus drivers
  - Live CAN thread, raw log recording, bus load tracking, firmware flashing, and HIL testing
- `daqstore` - Native host storage and file I/O
  - Local SQLite database, SuperDBC file loading, and recorded log directory parsing
- `daqviewer` - Portable telemetry viewer UI shared by desktop and web
- `daqapp` - Native desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- `daqweb` - Browser web shell hosting the telemetry viewer
- `daqcli` - Headless CLI for recorded log parsing and CSV export
- `daqcloud` - HTTP backend service over local telemetry storage
