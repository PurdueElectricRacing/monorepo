# DAQ Workspace

Rust workspace for PER telemetry, live CAN tooling, log parsing, and data services.

## Crates

- `daqcore` - telemetry logic shared across native and web builds
  - CAN frame/time representations, SuperDBC decoding/encoding/lookups
  - Time-series transfer formats and asset definitions
  - Bounded-LRU tile cache and multi-partition query engine
  - .log stitching/clock correlation
  - .log to out.csv conversion
- `daqlive` - Native hardware CAN runtime
  - CAN drivers
  - CAN thread
  - Locally logging
  - Bus load
  - Bootloader
  - HIL engine
- [`daqstore`](daqstore/README.md) - Native host storage and file I/O
  - Local SQLite database
  - SuperDBC archive
  - Parquet partition writer & reader
  - Idempotent .log import pipeline
  - SuperDBC file loading
  - Recorded log directory parsing
- `daqviewer` - Portable telemetry viewer UI shared by desktop and web
  - Pragmatic TEA domain core (ViewerModel, Action, Effect, HostEvent, bounded UndoHistory)
  - `egui_tiles` viewer shell with `CustomPaneHost` extension point for desktop-only hardware panes
- [`daqapp`](daqapp/README.md) - Native desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- `daqweb` - Browser web shell hosting the telemetry viewer
- [`daqcli`](daqcli/README.md) - Headless CLI for recorded log parsing and CSV export
- `daqcloud` - HTTP backend service over local telemetry storage

## Data Path

![DAQ data path](daq_data_path.drawio.png)
