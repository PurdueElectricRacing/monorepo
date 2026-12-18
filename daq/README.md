# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - Portable CAN domain types, SuperDBC decoding/encoding, and recorded `.log` parsing.
- `daqlive` - Native hardware CAN runtime: drivers (`CANnector`, `slcan`, UDP, loopback, simulated), `CanThread`, raw `.log` logger, bus-load tracking, STM32 bootloader, and HIL engine.
- `daqapp` - Desktop application for live CAN monitoring, flashing, HIL testing, and log viewing ([README](daqapp/README.md)).
- `daqcli` - Headless CLI for recorded `.log` parsing and export ([README](daqcli/README.md)).
- `daqcloud` - Data backend service.
