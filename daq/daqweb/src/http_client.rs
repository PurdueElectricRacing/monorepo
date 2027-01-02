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
