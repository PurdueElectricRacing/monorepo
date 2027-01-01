# PER DaqCloud

Stateless HTTP telemetry server backed by a `daqstore` directory. Serves catalog metadata, `postcard`-encoded `SignalSeries` tiles, archived SuperDBCs, and optionally a static `daqweb` SPA bundle over plain HTTP.

## Running

```bash
cargo run -p daqcloud -- \
    --bind 0.0.0.0:3000 \
    --store-dir <store directory> \
    [--static-dir <daqweb dist directory>] \
    [--rate-limit-rps 200] \
    [--rate-limit-burst 400]
```

### Options

| Flag | Env Var | Default | Description |
| --- | --- | --- | --- |
| `--bind` | `DAQCLOUD_BIND` | `0.0.0.0:3000` | Socket address to listen on |
| `--store-dir` | `DAQCLOUD_STORE_DIR` | `daqstore` | Path to the `daqstore` directory (`daqstore.db`, `superdbcs/`, `partitions/`) |
| `--static-dir` | `DAQCLOUD_STATIC_DIR` | *(disabled)* | Optional directory containing a built `daqweb` bundle (served with SPA fallback to `index.html`) |
| `--rate-limit-rps` | `DAQCLOUD_RATE_LIMIT_RPS` | `200` | Sustained per-IP token refill rate for `/api/*` requests |
| `--rate-limit-burst` | `DAQCLOUD_RATE_LIMIT_BURST` | `400` | Per-IP burst capacity for `/api/*` requests |

## HTTP API

| Method & Path | Response | Caching | Notes |
| --- | --- | --- | --- |
| `GET /healthz` | `text/plain` (`ok\n`) | — | Exempt from rate limiting |
| `GET /api/catalog` | `application/json` (`CatalogSnapshot`) | — | Consistent SQLite snapshot of days, partitions, active assets, active annotations, and SuperDBC metadata |
| `GET /api/partitions/{id}/series?signal=<msg.sig>&lod=<tier>` | `application/octet-stream` (`postcard` `SignalSeries`) | `public, max-age=31536000, immutable` | `lod` is one of `1hz`, `10hz`, `full_res`, `discrete`; absent signals return an empty series |
| `GET /api/superdbcs/{sha256}` | `application/json` | `public, max-age=31536000, immutable` | Verified against its SHA-256 content address |

- **Compression:** Responses support `gzip` when clients send `Accept-Encoding: gzip`.
- **Rate limiting:** `/api/*` endpoints apply a bounded-LRU per-IP token bucket and respond with `429 Too Many Requests`, a `Retry-After` header, and a JSON error body when exhausted.
- **Static SPA hosting:** When `--static-dir` is set, non-`/api/*` paths serve static files and fall back to `index.html` for client-side routes; unmatched `/api/*` paths always return JSON `404`.
