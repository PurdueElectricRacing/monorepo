use crate::{consts, rate_limit, routes, state};
use http_body_util::BodyExt as _;
use std::{collections::BTreeMap, fs, io::Read as _, iter, net, num};
use tower::ServiceExt as _;

struct TestFixture {
    _store_dir: tempfile::TempDir,
    _static_dir: Option<tempfile::TempDir>,
    app: axum::Router,
    partition_id: String,
    superdbc_sha256: String,
    superdbc_json: Vec<u8>,
}

impl TestFixture {
    fn build(rate_limit_cfg: rate_limit::RateLimitConfig, with_static: bool) -> Self {
        let store_dir = tempfile::tempdir().expect("store temp dir");
        let db = daqstore::db::Db::open(store_dir.path()).expect("open db");
        let archive = daqstore::superdbc_archive::SuperDbcArchive::new(store_dir.path());
        let writer = daqstore::partition::writer::PartitionWriter::new(store_dir.path());

        let superdbc_json = minimal_superdbc_json();
        let (archived, _database) = archive
            .archive_bytes(&superdbc_json)
            .expect("archive superdbc");

        db.upsert_superdbc_blob(&daqstore::db::models::SuperDbcBlob {
            sha256: archived.sha256.clone(),
            schema_version: archived.schema_version.clone(),
            created_at_ms: 1_000,
            byte_size: archived.byte_size,
        })
        .expect("upsert superdbc blob");

        db.upsert_asset(&daqstore::db::models::Asset {
            asset_id: "per27".to_owned(),
            name: "PER27".to_owned(),
            description: "2027 vehicle".to_owned(),
            updated_at_ms: 1_000,
            deleted: false,
        })
        .expect("upsert asset");
        db.upsert_asset_param(&daqstore::db::models::AssetParam {
            asset_id: "per27".to_owned(),
            param_key: "mass_kg".to_owned(),
            value: 210.5,
            unit: "kg".to_owned(),
        })
        .expect("upsert asset param");
        db.upsert_asset(&daqstore::db::models::Asset {
            asset_id: "retired".to_owned(),
            name: "Retired".to_owned(),
            description: String::new(),
            updated_at_ms: 1_000,
            deleted: true,
        })
        .expect("upsert deleted asset");

        let day_id = "2027-04-12-putnam".to_owned();
        db.upsert_track_day(&daqcore::catalog::TrackDay {
            day_id: day_id.clone(),
            date_iso: "2027-04-12".to_owned(),
            title: "Putnam Test".to_owned(),
            default_asset_id: Some("per27".to_owned()),
            notes: "Dry track".to_owned(),
            updated_at_ms: 1_000,
        })
        .expect("upsert track day");

        let partition_id = "part_0000000000000001".to_owned();
        let mut columns = BTreeMap::new();
        columns.insert(
            "pack_analog.pack_voltage".to_owned(),
            daqcore::ingest::decode::DecodedSignalColumn {
                is_discrete: false,
                samples: vec![
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 0,
                        utc_ms: 10_000,
                        ticks_ms: 100,
                        value: 400.0,
                        raw_int: 400,
                        enum_label: None,
                    },
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 1,
                        utc_ms: 10_050,
                        ticks_ms: 150,
                        value: 420.0,
                        raw_int: 420,
                        enum_label: None,
                    },
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 2,
                        utc_ms: 11_050,
                        ticks_ms: 1_150,
                        value: 410.0,
                        raw_int: 410,
                        enum_label: None,
                    },
                ],
            },
        );
        columns.insert(
            "faults.over_temp".to_owned(),
            daqcore::ingest::decode::DecodedSignalColumn {
                is_discrete: true,
                samples: vec![
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 0,
                        utc_ms: 10_000,
                        ticks_ms: 100,
                        value: 0.0,
                        raw_int: 0,
                        enum_label: Some("OK".to_owned()),
                    },
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 1,
                        utc_ms: 10_500,
                        ticks_ms: 600,
                        value: 1.0,
                        raw_int: 1,
                        enum_label: Some("FAULT".to_owned()),
                    },
                    daqcore::ingest::decode::DecodedSample {
                        frame_idx: 2,
                        utc_ms: 11_000,
                        ticks_ms: 1_100,
                        value: 1.0,
                        raw_int: 1,
                        enum_label: Some("FAULT".to_owned()),
                    },
                ],
            },
        );

        let decoded = daqcore::ingest::decode::DecodedPartition {
            start_utc_ms: 10_000,
            end_utc_ms: 11_050,
            frame_count: 3,
            source_file_indices: vec![0],
            columns,
        };
        writer
            .write_partition(&partition_id, &decoded)
            .expect("write partition");

        db.upsert_partition(&daqstore::db::models::Partition {
            partition_id: partition_id.clone(),
            day_id: day_id.clone(),
            asset_id: "per27".to_owned(),
            superdbc_hash: archived.sha256.clone(),
            boot_epoch: 0,
            start_utc_ms: 10_000,
            end_utc_ms: 11_050,
            clock_slope: 1.0,
            clock_intercept_ms: 9_900.0,
            clock_confidence: "GpsSynced".to_owned(),
            clock_rms_ms: 0.25,
        })
        .expect("upsert partition");

        db.upsert_annotation(&daqcore::annotation::Annotation {
            annotation_id: "ann-1".to_owned(),
            day_id: day_id.clone(),
            start_utc_ms: 10_000,
            end_utc_ms: Some(11_000),
            source: daqcore::annotation::AnnotationSource::Manual,
            category: "stint".to_owned(),
            priority: None,
            label: "Warmup".to_owned(),
            notes: String::new(),
            updated_at_ms: 1_000,
            deleted: false,
        })
        .expect("upsert active annotation");
        db.upsert_annotation(&daqcore::annotation::Annotation {
            annotation_id: "ann-deleted".to_owned(),
            day_id,
            start_utc_ms: 10_200,
            end_utc_ms: None,
            source: daqcore::annotation::AnnotationSource::Manual,
            category: "note".to_owned(),
            priority: None,
            label: "Deleted".to_owned(),
            notes: String::new(),
            updated_at_ms: 1_001,
            deleted: true,
        })
        .expect("upsert deleted annotation");

        let static_dir = with_static.then(|| {
            let dir = tempfile::tempdir().expect("static temp dir");
            fs::write(
                dir.path().join("index.html"),
                "<!doctype html><html><body>daqweb shell</body></html>",
            )
            .expect("write index.html");
            // Pad payload above tower-http's minimum compression threshold.
            let wasm_bytes: Vec<u8> = b"\0asm\x01\0\0\0"
                .iter()
                .copied()
                .chain(iter::repeat_n(0x2a, 256))
                .collect();
            fs::write(dir.path().join("app.wasm"), wasm_bytes).expect("write app.wasm");
            dir
        });

        let app_state = state::AppState::open(store_dir.path()).expect("open app state");
        let app = routes::router(
            app_state,
            routes::RouterConfig {
                rate_limit: rate_limit_cfg,
                static_dir: static_dir.as_ref().map(|dir| dir.path()),
            },
        );

        Self {
            _store_dir: store_dir,
            _static_dir: static_dir,
            app,
            partition_id,
            superdbc_sha256: archived.sha256,
            superdbc_json,
        }
    }

    fn default_fixture(with_static: bool) -> Self {
        Self::build(
            rate_limit::RateLimitConfig {
                requests_per_sec: consts::DEFAULT_RATE_LIMIT_RPS,
                burst: consts::DEFAULT_RATE_LIMIT_BURST,
            },
            with_static,
        )
    }

    async fn send(
        &self,
        request: http::Request<axum::body::Body>,
    ) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
        let response = self
            .app
            .clone()
            .oneshot(request)
            .await
            .expect("serve request");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes()
            .to_vec();
        (status, headers, bytes)
    }

    async fn get(&self, uri: &str) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
        let request = http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .expect("build request");
        self.send(request).await
    }

    async fn get_from_ip(
        &self,
        uri: &str,
        ip: net::Ipv4Addr,
    ) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
        let mut request = http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .expect("build request");
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(net::SocketAddr::V4(
                net::SocketAddrV4::new(ip, 40000),
            )));
        self.send(request).await
    }

    async fn get_gzip(&self, uri: &str) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
        let request = http::Request::builder()
            .uri(uri)
            .header(http::header::ACCEPT_ENCODING, "gzip")
            .body(axum::body::Body::empty())
            .expect("build request");
        self.send(request).await
    }
}

fn minimal_superdbc_json() -> Vec<u8> {
    let payload = serde_json::json!({
        "content_hash": "0".repeat(64),
        "versions": {
            "schema_version": daqcore::superdbc::model::SCHEMA_VERSION,
            "hash": "0000000"
        },
        "buses": {
            "VCAN": {
                "bus_id": 0,
                "baud_rate": 500_000,
                "nodes": [{ "name": "TEST", "is_external": false }],
                "messages": [{
                    "id": 100,
                    "is_extended_id": false,
                    "message_name": "pack_analog",
                    "transmitter": "TEST",
                    "receivers": [],
                    "length_bytes": 4,
                    "nominal_period_ms": 100,
                    "priority": 1,
                    "description": "",
                    "signals": [{
                        "signal_name": "pack_voltage",
                        "description": "",
                        "data_type": "float",
                        "raw_type": "float32",
                        "start_bit": 0,
                        "bit_length": 32,
                        "byte_order": "little_endian",
                        "scale": 1.0,
                        "offset": 0.0,
                        "limits": null,
                        "unit": "V",
                        "choices": null,
                        "display_format": null,
                        "canonical": "hv.pack_v",
                        "fault_priority": null
                    }]
                }]
            }
        }
    });
    serde_json::to_vec(&payload).expect("serialize superdbc json")
}

fn gunzip(bytes: &[u8]) -> Vec<u8> {
    let mut decoder = flate2::read::GzDecoder::new(bytes);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).expect("gunzip body");
    out
}

#[tokio::test]
async fn healthz_and_catalog_return_expected_responses() {
    let fixture = TestFixture::default_fixture(false);

    let (status, _headers, body) = fixture.get("/healthz").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, b"ok\n");

    let (status, headers, body) = fixture.get("/api/catalog").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("application/json")
    );

    let snapshot: daqcore::catalog::CatalogSnapshot =
        serde_json::from_slice(&body).expect("parse catalog snapshot");
    assert_eq!(snapshot.days.len(), 1);
    assert_eq!(snapshot.partitions.len(), 1);
    assert_eq!(
        snapshot.partitions[0].descriptor.partition_id,
        fixture.partition_id
    );
    assert_eq!(snapshot.assets.len(), 1);
    assert_eq!(snapshot.assets["per27"].param_value("mass_kg"), Some(210.5));
    assert_eq!(snapshot.annotations.len(), 1);
    assert_eq!(snapshot.annotations[0].annotation_id, "ann-1");
    assert_eq!(snapshot.superdbcs.len(), 1);
    assert_eq!(snapshot.superdbcs[0].sha256, fixture.superdbc_sha256);
}

#[tokio::test]
async fn series_and_superdbc_serve_immutable_payloads_and_validate_inputs() {
    let fixture = TestFixture::default_fixture(false);

    for (lod, signal, expected) in [
        (
            "full_res",
            "pack_analog.pack_voltage",
            daqcore::series::SignalSeries::Raw(vec![
                daqcore::series::RawSample {
                    utc_ms: 10_000,
                    value: 400.0,
                },
                daqcore::series::RawSample {
                    utc_ms: 10_050,
                    value: 420.0,
                },
                daqcore::series::RawSample {
                    utc_ms: 11_050,
                    value: 410.0,
                },
            ]),
        ),
        (
            "10hz",
            "pack_analog.pack_voltage",
            daqcore::series::SignalSeries::Envelope(vec![
                daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: 10_000,
                    min: 400.0,
                    max: 420.0,
                    mean: 410.0,
                },
                daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: 11_000,
                    min: 410.0,
                    max: 410.0,
                    mean: 410.0,
                },
            ]),
        ),
        (
            "1hz",
            "pack_analog.pack_voltage",
            daqcore::series::SignalSeries::Envelope(vec![
                daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: 10_000,
                    min: 400.0,
                    max: 420.0,
                    mean: 410.0,
                },
                daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: 11_000,
                    min: 410.0,
                    max: 410.0,
                    mean: 410.0,
                },
            ]),
        ),
        (
            "discrete",
            "faults.over_temp",
            daqcore::series::SignalSeries::Discrete(vec![
                daqcore::series::DiscreteInterval {
                    start_utc_ms: 10_000,
                    end_utc_ms: 10_500,
                    raw_int: 0,
                    label: "OK".to_owned(),
                },
                daqcore::series::DiscreteInterval {
                    start_utc_ms: 10_500,
                    end_utc_ms: 11_000,
                    raw_int: 1,
                    label: "FAULT".to_owned(),
                },
            ]),
        ),
    ] {
        let url = format!(
            "/api/partitions/{}/series?signal={signal}&lod={lod}",
            fixture.partition_id
        );
        let (status, headers, body) = fixture.get(&url).await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(
            headers
                .get(http::header::CONTENT_TYPE)
                .and_then(|val| val.to_str().ok()),
            Some("application/octet-stream")
        );
        assert_eq!(
            headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|val| val.to_str().ok()),
            Some(consts::IMMUTABLE_CACHE_CONTROL)
        );
        let decoded =
            daqcore::series::SignalSeries::from_postcard_bytes(&body).expect("decode postcard");
        assert_eq!(decoded, expected);
    }

    let absent_url = format!(
        "/api/partitions/{}/series?signal=missing.sig&lod=full_res",
        fixture.partition_id
    );
    let (status, _headers, body) = fixture.get(&absent_url).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        daqcore::series::SignalSeries::from_postcard_bytes(&body).expect("decode empty series"),
        daqcore::series::SignalSeries::Raw(Vec::new())
    );

    let (status, _, _) = fixture
        .get("/api/partitions/.hidden/series?signal=pack_analog.pack_voltage&lod=full_res")
        .await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let (status, _, _) = fixture
        .get("/api/partitions/part_missing/series?signal=pack_analog.pack_voltage&lod=full_res")
        .await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);

    let bad_lod = format!(
        "/api/partitions/{}/series?signal=pack_analog.pack_voltage&lod=bad",
        fixture.partition_id
    );
    let (status, _, _) = fixture.get(&bad_lod).await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let superdbc_url = format!("/api/superdbcs/{}", fixture.superdbc_sha256);
    let (status, headers, body) = fixture.get(&superdbc_url).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("application/json")
    );
    assert_eq!(
        headers
            .get(http::header::CACHE_CONTROL)
            .and_then(|val| val.to_str().ok()),
        Some(consts::IMMUTABLE_CACHE_CONTROL)
    );
    assert_eq!(body, fixture.superdbc_json);

    let (status, _, _) = fixture.get("/api/superdbcs/invalid").await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let missing_sha = "f".repeat(64);
    let (status, _, _) = fixture.get(&format!("/api/superdbcs/{missing_sha}")).await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn gzip_compresses_catalog_tiles_and_static_assets() {
    let fixture = TestFixture::default_fixture(true);

    let (status, headers, body) = fixture.get_gzip("/api/catalog").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_ENCODING)
            .and_then(|val| val.to_str().ok()),
        Some("gzip")
    );
    let snapshot: daqcore::catalog::CatalogSnapshot =
        serde_json::from_slice(&gunzip(&body)).expect("parse gunzipped catalog");
    assert_eq!(snapshot.days.len(), 1);

    let tile_url = format!(
        "/api/partitions/{}/series?signal=pack_analog.pack_voltage&lod=full_res",
        fixture.partition_id
    );
    let (status, headers, body) = fixture.get_gzip(&tile_url).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_ENCODING)
            .and_then(|val| val.to_str().ok()),
        Some("gzip")
    );
    let decoded = daqcore::series::SignalSeries::from_postcard_bytes(&gunzip(&body))
        .expect("decode gunzipped tile");
    assert_eq!(decoded.len(), 3);

    let (status, headers, body) = fixture.get_gzip("/app.wasm").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_ENCODING)
            .and_then(|val| val.to_str().ok()),
        Some("gzip")
    );
    assert!(gunzip(&body).starts_with(b"\0asm"));
}

#[tokio::test]
async fn rate_limiter_enforces_burst_isolates_ips_and_exempts_healthz() {
    let fixture = TestFixture::build(
        rate_limit::RateLimitConfig {
            requests_per_sec: num::NonZeroU32::new(1).expect("non-zero"),
            burst: num::NonZeroU32::new(2).expect("non-zero"),
        },
        false,
    );

    let client_a = net::Ipv4Addr::new(10, 0, 0, 1);
    let client_b = net::Ipv4Addr::new(10, 0, 0, 2);

    for _ in 0..2 {
        let (status, _, _) = fixture.get_from_ip("/api/catalog", client_a).await;
        assert_eq!(status, http::StatusCode::OK);
    }

    let (status, headers, body) = fixture.get_from_ip("/api/catalog", client_a).await;
    assert_eq!(status, http::StatusCode::TOO_MANY_REQUESTS);
    let retry_after: u64 = headers
        .get(http::header::RETRY_AFTER)
        .and_then(|val| val.to_str().ok())
        .and_then(|raw| raw.parse().ok())
        .expect("numeric retry-after header");
    assert!(retry_after >= 1);
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("parse 429 json");
    assert_eq!(parsed["error"], "rate limit exceeded");

    let (status, _, _) = fixture.get_from_ip("/api/catalog", client_b).await;
    assert_eq!(status, http::StatusCode::OK);

    let (status, _, body) = fixture.get_from_ip("/healthz", client_a).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, b"ok\n");
}

#[tokio::test]
async fn static_spa_serves_assets_and_falls_back_without_hijacking_api() {
    let fixture = TestFixture::default_fixture(true);

    let (status, headers, body) = fixture.get("/").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("text/html")
    );
    assert!(String::from_utf8_lossy(&body).contains("daqweb shell"));

    let (status, headers, body) = fixture.get("/app.wasm").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("application/wasm")
    );
    assert!(body.starts_with(b"\0asm"));

    let (status, headers, body) = fixture.get("/days/2027-04-12").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("text/html")
    );
    assert!(String::from_utf8_lossy(&body).contains("daqweb shell"));

    let (status, headers, body) = fixture.get("/api/does-not-exist").await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok()),
        Some("application/json")
    );
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("parse 404 json");
    assert!(parsed.get("error").is_some());
}
