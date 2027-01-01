# `daqcloud`

HTTP server over a `daqstore` directory. Serves catalog metadata, `postcard` `SignalSeries` tiles, archived SuperDBCs, and optionally a static `daqweb` bundle.

## Running

```bash
cargo run -p daqcloud -- --store-dir <dir>
```

Flags (all optional, also configurable via environment variables):

- `--bind` / `DAQCLOUD_BIND` - listen address (default: `0.0.0.0:3000`)
- `--store-dir` / `DAQCLOUD_STORE_DIR` - `daqstore` directory (default: `daqstore`)
- `--static-dir` / `DAQCLOUD_STATIC_DIR` - directory containing a built `daqweb` bundle (`index.html` required); falls back to `index.html` for non-`/api/*` routes
- `--rate-limit-rps` / `DAQCLOUD_RATE_LIMIT_RPS` - per-IP `/api/*` refill rate in req/s (default: `200`)
- `--rate-limit-burst` / `DAQCLOUD_RATE_LIMIT_BURST` - per-IP `/api/*` burst size (default: `400`)

## Routes

- `GET /healthz` - returns `ok\n` (not rate-limited)
- `GET /api/catalog` - JSON `CatalogSnapshot` of days, partitions, active assets, active annotations, and SuperDBC metadata
- `GET /api/partitions/{id}/series?signal=<msg.sig>&lod=<1hz|10hz|full_res|discrete>` - `postcard`-encoded `SignalSeries` (`application/octet-stream`, cached `immutable`); absent signals return an empty series
- `GET /api/superdbcs/{sha256}` - raw archived SuperDBC JSON (`application/json`, cached `immutable`)

All responses support `gzip` via `Accept-Encoding: gzip`. Unmatched `/api/*` paths return JSON `404`.
