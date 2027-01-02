use std::sync::mpsc;

#[derive(serde::Deserialize)]
struct ApiErrorBody {
    error: String,
}

fn build_api_url(base_url: &str, segments: &[&str], query: &[(&str, &str)]) -> String {
    const DUMMY_ORIGIN: &str = "http://daqweb.local";

    let trimmed = base_url.trim().trim_end_matches('/');
    let is_relative = trimmed.is_empty() || trimmed.starts_with('/');
    let seed = if is_relative {
        format!("{DUMMY_ORIGIN}{trimmed}")
    } else {
        trimmed.to_owned()
    };

    let Ok(mut parsed) = url::Url::parse(&seed) else {
        let mut fallback = format!("{trimmed}/{}", segments.join("/"));
        if !query.is_empty() {
            let mut pairs = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in query {
                pairs.append_pair(k, v);
            }
            fallback.push('?');
            fallback.push_str(&pairs.finish());
        }
        return fallback;
    };

    if let Ok(mut path_segments) = parsed.path_segments_mut() {
        path_segments.pop_if_empty();
        for segment in segments {
            path_segments.push(segment);
        }
    }
    if !query.is_empty() {
        let mut pairs = parsed.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }

    let full = parsed.to_string();
    if is_relative {
        full.strip_prefix(DUMMY_ORIGIN).unwrap_or(&full).to_owned()
    } else {
        full
    }
}

pub fn catalog_url(base_url: &str) -> String {
    build_api_url(base_url, &["api", "catalog"], &[])
}

pub fn series_url(base_url: &str, key: &daqcore::query::tile::TileKey) -> String {
    build_api_url(
        base_url,
        &["api", "partitions", &key.partition_id, "series"],
        &[("signal", &key.signal_key), ("lod", key.lod.as_str())],
    )
}

pub fn superdbc_url(base_url: &str, sha256: &str) -> String {
    build_api_url(base_url, &["api", "superdbcs", sha256], &[])
}

fn response_bytes(response: Result<ehttp::Response, String>) -> Result<Vec<u8>, String> {
    let response = response.map_err(|err| format!("network error: {err}"))?;
    if response.ok {
        return Ok(response.bytes);
    }

    let detail = serde_json::from_slice::<ApiErrorBody>(&response.bytes)
        .map(|body| body.error)
        .ok()
        .or_else(|| {
            let text = String::from_utf8_lossy(&response.bytes).trim().to_owned();
            (!text.is_empty()).then_some(text)
        })
        .or_else(|| {
            let status_text = response.status_text.trim();
            (!status_text.is_empty()).then(|| status_text.to_owned())
        });

    match detail {
        Some(detail) => Err(format!("HTTP {}: {detail}", response.status)),
        None => Err(format!("HTTP {}", response.status)),
    }
}

pub fn decode_catalog_response(
    response: Result<ehttp::Response, String>,
    source: daqviewer::effect::CatalogSource,
) -> daqviewer::effect::HostEvent {
    let result = response_bytes(response).and_then(|bytes| {
        serde_json::from_slice::<daqcore::catalog::CatalogSnapshot>(&bytes)
            .map_err(|err| format!("invalid catalog JSON: {err}"))
    });
    match result {
        Ok(snapshot) => daqviewer::effect::HostEvent::CatalogLoaded { source, snapshot },
        Err(error) => daqviewer::effect::HostEvent::CatalogFailed { source, error },
    }
}

pub fn decode_series_response(
    response: Result<ehttp::Response, String>,
    key: daqcore::query::tile::TileKey,
) -> daqviewer::effect::HostEvent {
    let result = response_bytes(response).and_then(|bytes| {
        daqcore::series::SignalSeries::from_postcard_bytes(&bytes)
            .map_err(|err| format!("invalid tile postcard: {err}"))
    });
    match result {
        Ok(series) => daqviewer::effect::HostEvent::TileLoaded { key, series },
        Err(error) => daqviewer::effect::HostEvent::TileFailed { key, error },
    }
}

pub fn decode_superdbc_response(
    response: Result<ehttp::Response, String>,
    sha256: String,
) -> daqviewer::effect::HostEvent {
    let result = response_bytes(response).and_then(|bytes| {
        daqcore::superdbc::database::Database::from_json_bytes(&bytes)
            .map(Box::new)
            .map_err(|err| format!("invalid SuperDBC JSON: {err}"))
    });
    match result {
        Ok(database) => daqviewer::effect::HostEvent::SuperDbcLoaded { sha256, database },
        Err(error) => daqviewer::effect::HostEvent::SuperDbcFailed { sha256, error },
    }
}

/// Asynchronous HTTP client against `daqcloud` that delivers completions as viewer host events.
pub struct CloudClient {
    base_url: String,
    tx: mpsc::Sender<daqviewer::effect::HostEvent>,
    rx: mpsc::Receiver<daqviewer::effect::HostEvent>,
}

impl CloudClient {
    pub fn new(base_url: String) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { base_url, tx, rx }
    }

    pub fn fetch_catalog(&self, source: daqviewer::effect::CatalogSource, ctx: &egui::Context) {
        let url = catalog_url(&self.base_url);
        self.spawn_get(url, ctx, move |resp| decode_catalog_response(resp, source));
    }

    pub fn fetch_tile(&self, key: daqcore::query::tile::TileKey, ctx: &egui::Context) {
        let url = series_url(&self.base_url, &key);
        self.spawn_get(url, ctx, move |resp| decode_series_response(resp, key));
    }

    pub fn fetch_superdbc(&self, sha256: String, ctx: &egui::Context) {
        let url = superdbc_url(&self.base_url, &sha256);
        self.spawn_get(url, ctx, move |resp| decode_superdbc_response(resp, sha256));
    }

    pub fn drain_events(&self) -> Vec<daqviewer::effect::HostEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        events
    }

    fn spawn_get<F>(&self, url: String, ctx: &egui::Context, decode: F)
    where
        F: FnOnce(Result<ehttp::Response, String>) -> daqviewer::effect::HostEvent + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        ehttp::fetch(ehttp::Request::get(url), move |response| {
            let _ = tx.send(decode(response));
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::http_client;

    fn ok_response(bytes: Vec<u8>) -> Result<ehttp::Response, String> {
        Ok(ehttp::Response {
            url: String::new(),
            ok: true,
            status: 200,
            status_text: "OK".to_owned(),
            bytes,
            headers: ehttp::Headers::default(),
        })
    }

    fn err_response(
        status: u16,
        status_text: &str,
        body: &[u8],
    ) -> Result<ehttp::Response, String> {
        Ok(ehttp::Response {
            url: String::new(),
            ok: false,
            status,
            status_text: status_text.to_owned(),
            bytes: body.to_vec(),
            headers: ehttp::Headers::default(),
        })
    }

    #[test]
    fn builds_absolute_and_relative_api_urls() {
        let key = daqcore::query::tile::TileKey {
            partition_id: "part 1/a".to_owned(),
            signal_key: "imu.accel y+z".to_owned(),
            lod: daqcore::series::LodTier::Overview10Hz,
        };

        assert_eq!(
            http_client::catalog_url("http://192.168.1.50:3000/"),
            "http://192.168.1.50:3000/api/catalog"
        );
        assert_eq!(http_client::catalog_url(""), "/api/catalog");
        assert_eq!(
            http_client::series_url("http://192.168.1.50:3000", &key),
            "http://192.168.1.50:3000/api/partitions/part%201%2Fa/series?signal=imu.accel+y%2Bz&lod=10hz"
        );
        assert_eq!(
            http_client::superdbc_url("http://192.168.1.50:3000", "deadbeef"),
            "http://192.168.1.50:3000/api/superdbcs/deadbeef"
        );
    }

    #[test]
    fn decodes_catalog_success_and_error() {
        let snapshot = daqcore::catalog::CatalogSnapshot {
            days: vec![daqcore::catalog::TrackDay {
                day_id: "2027-04-12-putnam".to_owned(),
                date_iso: "2027-04-12".to_owned(),
                title: "Putnam".to_owned(),
                default_asset_id: None,
                notes: String::new(),
                updated_at_ms: 0,
            }],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&snapshot).expect("serialize snapshot");

        let event = http_client::decode_catalog_response(
            ok_response(bytes),
            daqviewer::effect::CatalogSource::Remote,
        );
        match event {
            daqviewer::effect::HostEvent::CatalogLoaded { source, snapshot } => {
                assert_eq!(source, daqviewer::effect::CatalogSource::Remote);
                assert_eq!(snapshot.days.len(), 1);
                assert_eq!(snapshot.days[0].day_id, "2027-04-12-putnam");
            }
            other => panic!("expected CatalogLoaded, got {other:?}"),
        }

        let err_event = http_client::decode_catalog_response(
            err_response(503, "Service Unavailable", br#"{"error":"store offline"}"#),
            daqviewer::effect::CatalogSource::Remote,
        );
        match err_event {
            daqviewer::effect::HostEvent::CatalogFailed { source, error } => {
                assert_eq!(source, daqviewer::effect::CatalogSource::Remote);
                assert_eq!(error, "HTTP 503: store offline");
            }
            other => panic!("expected CatalogFailed, got {other:?}"),
        }
    }

    #[test]
    fn decodes_postcard_series_success_and_corruption() {
        let key = daqcore::query::tile::TileKey {
            partition_id: "part-001".to_owned(),
            signal_key: "bms.voltage".to_owned(),
            lod: daqcore::series::LodTier::FullRes,
        };
        let series = daqcore::series::SignalSeries::Raw(vec![daqcore::series::RawSample {
            utc_ms: 1_000,
            value: 398.5,
        }]);
        let bytes = series.to_postcard_bytes().expect("encode postcard");

        let event = http_client::decode_series_response(ok_response(bytes), key.clone());
        match event {
            daqviewer::effect::HostEvent::TileLoaded {
                key: got_key,
                series: got_series,
            } => {
                assert_eq!(got_key, key);
                assert_eq!(got_series, series);
            }
            other => panic!("expected TileLoaded, got {other:?}"),
        }

        let bad_event = http_client::decode_series_response(ok_response(vec![0xff, 0xff]), key);
        assert!(matches!(
            bad_event,
            daqviewer::effect::HostEvent::TileFailed { .. }
        ));
    }

    #[test]
    fn decodes_superdbc_network_and_json_errors() {
        let event =
            http_client::decode_superdbc_response(Err("timed out".to_owned()), "abc123".to_owned());
        match event {
            daqviewer::effect::HostEvent::SuperDbcFailed { sha256, error } => {
                assert_eq!(sha256, "abc123");
                assert_eq!(error, "network error: timed out");
            }
            other => panic!("expected SuperDbcFailed, got {other:?}"),
        }
    }
}
