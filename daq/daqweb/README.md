# `daqweb`

WebAssembly browser shell for `daqviewer` served statically by `daqcloud`.

## Build

Enter the Nix dev shell (which provides `rustc` with `wasm32-unknown-unknown` and the pinned `wasm-bindgen` CLI) and run:

```bash
python3 daq/daqweb/build_web.py
```

This builds `daq/daqweb/dist/` (`index.html`, `assets/daqweb.js`, and `assets/daqweb_bg.wasm`), which is gitignored.

## Serving with `daqcloud`

```bash
cargo run -p daqcloud -- --store-dir /path/to/daqstore --static-dir daq/daqweb/dist
```

Open `http://<host>:3000/` in a browser.

## Capabilities

- Fetches catalog metadata (`GET /api/catalog`), `postcard` telemetry tiles (`GET /api/partitions/{id}/series`), and archived SuperDBCs (`GET /api/superdbcs/{sha256}`) over plain HTTP `GET`.
- Synchronizes the active day, viewport range, and playhead with URL query parameters (`?day=...&start=...&end=...&playhead=...`) for shareable deep links.
- Persists theme and zoom preferences in `localStorage`.
- On insecure plain-HTTP origins where `navigator.clipboard` is unavailable, routes Share Link requests through `Modal::CopyFallback` with pre-selected text.
