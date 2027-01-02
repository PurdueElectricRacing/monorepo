use std::sync::mpsc;

#[derive(serde::Deserialize)]
struct ApiErrorBody {
    error: String,
}

fn catalog_url(base_url: &str) -> String {
    format!("{}/api/catalog", base_url.trim_end_matches('/'))
}

fn series_url(base_url: &str, key: &daqcore::query::tile::TileKey) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("signal", &key.signal_key)
        .append_pair("lod", key.lod.as_str())
        .finish();
    format!(
        "{}/api/partitions/{}/series?{query}",
        base_url.trim_end_matches('/'),
        key.partition_id,
    )
}

fn superdbc_url(base_url: &str, sha256: &str) -> String {
    format!("{}/api/superdbcs/{sha256}", base_url.trim_end_matches('/'))
}

fn response_bytes(response: Result<ehttp::Response, String>) -> Result<Vec<u8>, String> {
    let response = response.map_err(|err| format!("network error: {err}"))?;
    if response.ok {
        return Ok(response.bytes);
    }

    let detail = serde_json::from_slice::<ApiErrorBody>(&response.bytes)
        .map(|body| body.error)
        .unwrap_or_else(|_| String::from_utf8_lossy(&response.bytes).into_owned());
    let detail = detail.trim();
    let detail = if detail.is_empty() {
        response.status_text.trim()
    } else {
        detail
    };
    if detail.is_empty() {
        Err(format!("HTTP {}", response.status))
    } else {
        Err(format!("HTTP {}: {detail}", response.status))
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
        self.spawn_get(url, ctx, move |response| {
            let result = response_bytes(response).and_then(|bytes| {
                serde_json::from_slice::<daqcore::catalog::CatalogSnapshot>(&bytes)
                    .map_err(|err| format!("invalid catalog JSON: {err}"))
            });
            match result {
                Ok(snapshot) => daqviewer::effect::HostEvent::CatalogLoaded { source, snapshot },
                Err(error) => daqviewer::effect::HostEvent::CatalogFailed { source, error },
            }
        });
    }

    pub fn fetch_tile(&self, key: daqcore::query::tile::TileKey, ctx: &egui::Context) {
        let url = series_url(&self.base_url, &key);
        self.spawn_get(url, ctx, move |response| {
            let result = response_bytes(response).and_then(|bytes| {
                daqcore::series::SignalSeries::from_postcard_bytes(&bytes)
                    .map_err(|err| format!("invalid tile postcard: {err}"))
            });
            match result {
                Ok(series) => daqviewer::effect::HostEvent::TileLoaded { key, series },
                Err(error) => daqviewer::effect::HostEvent::TileFailed { key, error },
            }
        });
    }

    pub fn fetch_superdbc(&self, sha256: String, ctx: &egui::Context) {
        let url = superdbc_url(&self.base_url, &sha256);
        self.spawn_get(url, ctx, move |response| {
            let result = response_bytes(response).and_then(|bytes| {
                daqcore::superdbc::database::Database::from_json_bytes(&bytes)
                    .map(Box::new)
                    .map_err(|err| format!("invalid SuperDBC JSON: {err}"))
            });
            match result {
                Ok(database) => daqviewer::effect::HostEvent::SuperDbcLoaded { sha256, database },
                Err(error) => daqviewer::effect::HostEvent::SuperDbcFailed { sha256, error },
            }
        });
    }

    pub fn drain_events(&self) -> impl Iterator<Item = daqviewer::effect::HostEvent> + '_ {
        self.rx.try_iter()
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
