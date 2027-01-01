use http_body_util::BodyExt as _;
use std::collections::BTreeMap;
use tower::ServiceExt as _;

struct TestFixture {
    _dir: tempfile::TempDir,
    app: axum::Router,
    partition_id: String,
    superdbc_sha256: String,
    superdbc_json: Vec<u8>,
}

impl TestFixture {
    fn build() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = daqstore::db::Db::open(dir.path()).expect("open db");
        let archive = daqstore::superdbc_archive::SuperDbcArchive::new(dir.path());
        let writer = daqstore::partition::writer::PartitionWriter::new(dir.path());

        let doc = daqcore::superdbc::database::Database::builder()
            .signal("pack_analog", "pack_voltage", "V", Some("hv.pack_v"))
            .fault_signal(
                "faults",
                "over_temp",
                daqcore::superdbc::message::FaultPriority::Error,
                None,
            )
            .build_document()
            .expect("build superdbc document");
        let superdbc_json = serde_json::to_vec(&doc).expect("serialize superdbc");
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
            asset_id: "deleted_bench".to_owned(),
            name: "Old Bench".to_owned(),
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

        db.upsert_derived_signal(&daqcore::catalog::DerivedSignalDef {
            formula_id: "hv.power_kw".to_owned(),
            display_name: "Pack Power".to_owned(),
            category: "Powertrain".to_owned(),
            expression: "hv.pack_v * hv.pack_i / 1000".to_owned(),
            unit: "kW".to_owned(),
            description: String::new(),
            updated_at_ms: 1_000,
            deleted: false,
        })
        .expect("upsert derived signal");

        let state = daqcloud::AppState::open(dir.path()).expect("open app state");
        let app = daqcloud::build_router(state);

        Self {
            _dir: dir,
            app,
            partition_id,
            superdbc_sha256: archived.sha256,
            superdbc_json,
        }
    }

    async fn get(&self, uri: &str) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
        let request = http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .expect("build request");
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
}

#[tokio::test]
async fn healthz_returns_ok() {
    let fixture = TestFixture::build();
    let (status, _headers, body) = fixture.get("/healthz").await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, b"ok\n");
}

#[tokio::test]
async fn catalog_returns_full_snapshot_without_deleted_rows() {
    let fixture = TestFixture::build();
    let (status, headers, body) = fixture.get("/api/v1/catalog").await;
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
    assert_eq!(snapshot.days[0].day_id, "2027-04-12-putnam");
    assert_eq!(snapshot.partitions.len(), 1);
    assert_eq!(
        snapshot.partitions[0].descriptor.partition_id,
        fixture.partition_id
    );
    assert_eq!(
        snapshot.partitions[0].clock_confidence,
        daqcore::ingest::clock::ClockConfidence::GpsSynced
    );
    assert_eq!(snapshot.assets.len(), 1);
    assert_eq!(snapshot.assets["per27"].param_value("mass_kg"), Some(210.5));
    assert_eq!(snapshot.annotations.len(), 1);
    assert_eq!(snapshot.annotations[0].annotation_id, "ann-1");
    assert_eq!(snapshot.derived_signals.len(), 1);
    assert_eq!(snapshot.derived_signals[0].formula_id, "hv.power_kw");
    assert_eq!(snapshot.superdbcs.len(), 1);
    assert_eq!(snapshot.superdbcs[0].sha256, fixture.superdbc_sha256);
}

#[tokio::test]
async fn series_serves_all_lod_tiers_as_postcard_with_immutable_cache() {
    let fixture = TestFixture::build();

    let full_url = format!(
        "/api/v1/partitions/{}/series?signal=pack_analog.pack_voltage&lod=full_res",
        fixture.partition_id
    );
    let (status, headers, body) = fixture.get(&full_url).await;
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
        Some(daqcloud::consts::IMMUTABLE_CACHE_CONTROL)
    );
    let decoded = daqcore::series::SignalSeries::from_postcard_bytes(&body)
        .expect("decode full_res postcard");
    assert_eq!(
        decoded,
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
        ])
    );

    // Second request exercises the cached PartitionReader path.
    let overview_10hz_url = format!(
        "/api/v1/partitions/{}/series?signal=pack_analog.pack_voltage&lod=10hz",
        fixture.partition_id
    );
    let (status, _headers, body) = fixture.get(&overview_10hz_url).await;
    assert_eq!(status, http::StatusCode::OK);
    let decoded =
        daqcore::series::SignalSeries::from_postcard_bytes(&body).expect("decode 10hz postcard");
    assert_eq!(
        decoded,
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
        ])
    );

    let overview_1hz_url = format!(
        "/api/v1/partitions/{}/series?signal=pack_analog.pack_voltage&lod=1hz",
        fixture.partition_id
    );
    let (status, _headers, body) = fixture.get(&overview_1hz_url).await;
    assert_eq!(status, http::StatusCode::OK);
    let decoded =
        daqcore::series::SignalSeries::from_postcard_bytes(&body).expect("decode 1hz postcard");
    assert_eq!(
        decoded,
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
        ])
    );

    let discrete_url = format!(
        "/api/v1/partitions/{}/series?signal=faults.over_temp&lod=discrete",
        fixture.partition_id
    );
    let (status, _headers, body) = fixture.get(&discrete_url).await;
    assert_eq!(status, http::StatusCode::OK);
    let decoded = daqcore::series::SignalSeries::from_postcard_bytes(&body)
        .expect("decode discrete postcard");
    assert_eq!(
        decoded,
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
        ])
    );
}

#[tokio::test]
async fn series_returns_empty_payload_for_absent_signal() {
    let fixture = TestFixture::build();
    let url = format!(
        "/api/v1/partitions/{}/series?signal=missing.channel&lod=full_res",
        fixture.partition_id
    );
    let (status, headers, body) = fixture.get(&url).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CACHE_CONTROL)
            .and_then(|val| val.to_str().ok()),
        Some(daqcloud::consts::IMMUTABLE_CACHE_CONTROL)
    );
    let decoded = daqcore::series::SignalSeries::from_postcard_bytes(&body)
        .expect("decode empty series postcard");
    assert_eq!(decoded, daqcore::series::SignalSeries::Raw(Vec::new()));
}

#[tokio::test]
async fn series_rejects_invalid_inputs_and_missing_partitions() {
    let fixture = TestFixture::build();

    let (status, _, _) = fixture
        .get("/api/v1/partitions/.hidden/series?signal=pack_analog.pack_voltage&lod=full_res")
        .await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let (status, _, _) = fixture
        .get("/api/v1/partitions/part_missing/series?signal=pack_analog.pack_voltage&lod=full_res")
        .await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);

    let empty_signal = format!(
        "/api/v1/partitions/{}/series?signal=%20&lod=full_res",
        fixture.partition_id
    );
    let (status, _, _) = fixture.get(&empty_signal).await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let bad_lod = format!(
        "/api/v1/partitions/{}/series?signal=pack_analog.pack_voltage&lod=invalid",
        fixture.partition_id
    );
    let (status, _, _) = fixture.get(&bad_lod).await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn superdbc_serves_archived_json_and_validates_hash() {
    let fixture = TestFixture::build();

    let url = format!("/api/v1/superdbcs/{}", fixture.superdbc_sha256);
    let (status, headers, body) = fixture.get(&url).await;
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
        Some(daqcloud::consts::IMMUTABLE_CACHE_CONTROL)
    );
    assert_eq!(body, fixture.superdbc_json);
    daqcore::superdbc::database::Database::from_json_bytes(&body)
        .expect("parse served superdbc json");

    let (status, _, _) = fixture.get("/api/v1/superdbcs/not-a-hash").await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);

    let missing_sha = "f".repeat(64);
    let (status, _, _) = fixture
        .get(&format!("/api/v1/superdbcs/{missing_sha}"))
        .await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unknown_api_paths_return_json_not_found() {
    let fixture = TestFixture::build();

    for path in ["/api/v1/nonexistent", "/api/unknown"] {
        let (status, headers, body) = fixture.get(path).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(
            headers
                .get(http::header::CONTENT_TYPE)
                .and_then(|val| val.to_str().ok()),
            Some("application/json")
        );
        let parsed: serde_json::Value = serde_json::from_slice(&body).expect("parse error json");
        assert!(parsed.get("error").is_some());
    }
}
