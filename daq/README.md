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
  - TEA domain core: ViewerModel, Action, Effect, HostEvent, UndoHistory
  - Viewer shell (with extension point)
- [`daqapp`](daqapp/README.md) - Native desktop application for live CAN monitoring, flashing, HIL testing, and log viewing
- [`daqweb`](daqweb/README.md) - Browser WASM shell hosting `daqviewer` against `daqcloud`
  - Asynchronous HTTP catalog, `postcard` tile, and SuperDBC client (`CloudClient`)
  - URL query deep-link sync, `localStorage` preferences, and plain-HTTP share-link fallback (`BrowserEnv`)
  - Release WASM bundle script (`build_web.sh`) served by `daqcloud --static-dir`
- [`daqcli`](daqcli/README.md) - Headless CLI for recorded log parsing and CSV export
- [`daqcloud`](daqcloud/README.md) - Stateless HTTP backend service over `daqstore`
  - Catalog snapshot, `postcard` tile, and SuperDBC read API
  - Per-IP rate limiting
  - gzip response compression
  - Static `daqweb` SPA hosting

## Data Path

![DAQ data path](daq_data_path.drawio.png)
