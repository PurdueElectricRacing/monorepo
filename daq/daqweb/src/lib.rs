pub mod deep_link;
pub mod env;
pub mod http_client;

use std::{mem, num};

const MAX_TILE_ENTRIES: num::NonZeroUsize = num::NonZeroUsize::new(512).expect("non-zero");
const MAX_UNDO_DEPTH: num::NonZeroUsize = num::NonZeroUsize::new(64).expect("non-zero");
const SETTINGS_STORAGE_KEY: &str = "per_daqweb_settings_v1";

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct WebSettings {
    theme: daqviewer::ui::theme::Theme,
    zoom_factor: f32,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            theme: daqviewer::ui::theme::Theme::Light,
            zoom_factor: daqviewer::model::DEFAULT_ZOOM_FACTOR,
        }
    }
}

pub struct WebApp<E: env::BrowserEnv> {
    pub viewer: daqviewer::model::ViewerModel,
    custom_host: daqviewer::host::NoopPaneHost,
    effects: Vec<daqviewer::effect::Effect>,
    browser: E,
    client: http_client::CloudClient,
    last_synced_url: String,
    last_saved_settings: WebSettings,
}

impl<E: env::BrowserEnv> WebApp<E> {
    pub fn new(browser: E) -> Self {
        let mut viewer = daqviewer::model::ViewerModel::new(MAX_TILE_ENTRIES, MAX_UNDO_DEPTH);
        let mut effects = Vec::new();

        let settings = browser
            .load_storage(SETTINGS_STORAGE_KEY)
            .and_then(|raw| serde_json::from_str::<WebSettings>(&raw).ok())
            .unwrap_or_default();
        viewer.apply(
            daqviewer::action::Action::SetTheme(settings.theme),
            &mut effects,
        );
        viewer.apply(
            daqviewer::action::Action::SetZoomFactor(settings.zoom_factor),
            &mut effects,
        );

        let initial_link = deep_link::DeepLink::from_query(&browser.search());
        initial_link.apply_to(&mut viewer, &mut effects);
        viewer.undo.clear();

        // Kick off an initial catalog fetch on the first frame once egui::Context is available.
        effects.push(daqviewer::effect::Effect::RefreshCatalog(
            daqviewer::effect::CatalogSource::Remote,
        ));

        let client = http_client::CloudClient::new(browser.origin_url());
        let last_synced_url = format!("{}{}", browser.pathname(), browser.search());
        let last_saved_settings = WebSettings {
            theme: viewer.theme,
            zoom_factor: viewer.zoom_factor,
        };

        Self {
            viewer,
            custom_host: daqviewer::host::NoopPaneHost,
            effects,
            browser,
            client,
            last_synced_url,
            last_saved_settings,
        }
    }

    pub fn browser(&self) -> &E {
        &self.browser
    }

    pub fn share_url(&self) -> String {
        deep_link::DeepLink::from_viewer(&self.viewer)
            .build_share_url(&self.browser.origin_url(), &self.browser.pathname())
    }

    pub fn sync_url(&mut self) {
        let next_url = deep_link::DeepLink::from_viewer(&self.viewer)
            .build_relative_url(&self.browser.pathname());
        if next_url != self.last_synced_url {
            self.browser.replace_url(&next_url);
            self.last_synced_url = next_url;
        }
    }

    pub fn sync_settings(&mut self) {
        let current = WebSettings {
            theme: self.viewer.theme,
            zoom_factor: self.viewer.zoom_factor,
        };
        if current != self.last_saved_settings
            && let Ok(serialized) = serde_json::to_string(&current)
        {
            self.browser.save_storage(SETTINGS_STORAGE_KEY, &serialized);
            self.last_saved_settings = current;
        }
    }

    pub fn handle_share_link(&mut self, ctx: Option<&egui::Context>) {
        let url = self.share_url();
        if self.browser.is_secure_context() {
            if let Some(ctx) = ctx {
                ctx.copy_text(url);
            }
            return;
        }

        // Plain HTTP bare-IP origins cannot use navigator.clipboard; attempt legacy execCommand
        // copy as best effort and still show the pre-selected copy modal so Ctrl+C/Cmd+C works.
        let _ = self.browser.copy_text_fallback(&url);
        let mut follow_up = Vec::new();
        self.viewer.apply(
            daqviewer::action::Action::OpenOverlay(daqviewer::ui::overlay::Modal::CopyFallback {
                title: "Share Link".to_owned(),
                text: url,
            }),
            &mut follow_up,
        );
        self.effects.extend(follow_up);
    }

    fn drain_effects(&mut self, ctx: &egui::Context) {
        let pending = mem::take(&mut self.effects);
        for effect in pending {
            match effect {
                daqviewer::effect::Effect::FetchTile(key) => self.client.fetch_tile(key, ctx),
                daqviewer::effect::Effect::FetchSuperDbc(sha256) => {
                    self.client.fetch_superdbc(sha256, ctx);
                }
                daqviewer::effect::Effect::RefreshCatalog(source) => {
                    self.client.fetch_catalog(source, ctx);
                }
                daqviewer::effect::Effect::CopyShareUrl => self.handle_share_link(Some(ctx)),
            }
        }
    }
}

impl<E: env::BrowserEnv> eframe::App for WebApp<E> {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        for event in self.client.drain_events() {
            self.viewer.on_host_event(event);
        }

        self.viewer
            .show(ui, &mut self.custom_host, &mut self.effects);
        self.drain_effects(ui.ctx());
        self.sync_url();
        self.sync_settings();

        if self.viewer.take_repaint_request() {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use crate::{WebApp, env};
    use wasm_bindgen::JsCast as _;

    /// Mount `daqweb` onto the canvas element identified by `canvas_id`.
    #[wasm_bindgen::prelude::wasm_bindgen]
    pub async fn start(canvas_id: &str) -> Result<(), wasm_bindgen::JsValue> {
        eframe::WebLogger::init(log::LevelFilter::Info).ok();

        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| wasm_bindgen::JsValue::from_str("missing browser window/document"))?;
        let canvas = document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| wasm_bindgen::JsValue::from_str("canvas element not found"))?
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .map_err(|_| wasm_bindgen::JsValue::from_str("element is not an HtmlCanvasElement"))?;

        let web_options = eframe::WebOptions::default();
        eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|_cc| Ok(Box::new(WebApp::new(env::WasmBrowserEnv)))),
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use crate::env::BrowserEnv as _;
    use crate::{WebApp, env};

    fn sample_catalog(
        day_id: &str,
        start_utc_ms: i64,
        end_utc_ms: i64,
    ) -> daqcore::catalog::CatalogSnapshot {
        daqcore::catalog::CatalogSnapshot {
            days: vec![daqcore::catalog::TrackDay {
                day_id: day_id.to_owned(),
                date_iso: "2027-04-12".to_owned(),
                title: "Putnam".to_owned(),
                default_asset_id: None,
                notes: String::new(),
                updated_at_ms: 0,
            }],
            partitions: vec![daqcore::catalog::PartitionSummary {
                day_id: day_id.to_owned(),
                descriptor: daqcore::query::PartitionDescriptor {
                    partition_id: "part-001".to_owned(),
                    start_utc_ms,
                    end_utc_ms,
                    superdbc_hash: "abc123".to_owned(),
                    asset_id: "per27".to_owned(),
                },
                clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn deep_link_survives_async_catalog_load_and_syncs_url() {
        let browser = env::MemoryBrowserEnv::new(
            "http://192.168.1.50:3000",
            "/",
            "?day=2027-04-12-putnam&start=2000&end=4000&playhead=3000",
        );
        let mut app = WebApp::new(browser);

        assert!(!app.viewer.undo.can_undo());
        assert_eq!(app.viewer.active_day.as_deref(), Some("2027-04-12-putnam"));
        assert_eq!(app.viewer.timeline.start_utc_ms, 2000);
        assert_eq!(app.viewer.timeline.end_utc_ms, 4000);
        assert_eq!(app.viewer.timeline.playhead_utc_ms, 3000);

        // Async catalog arrival with a wider day range must not clobber the deep-linked viewport.
        app.viewer
            .on_host_event(daqviewer::effect::HostEvent::CatalogLoaded {
                source: daqviewer::effect::CatalogSource::Remote,
                snapshot: sample_catalog("2027-04-12-putnam", 0, 10_000),
            });
        assert_eq!(app.viewer.timeline.start_utc_ms, 2000);
        assert_eq!(app.viewer.timeline.end_utc_ms, 4000);
        assert_eq!(app.viewer.timeline.playhead_utc_ms, 3000);

        // Moving the viewport updates the browser address bar query parameters.
        let mut effects = Vec::new();
        app.viewer.apply(
            daqviewer::action::Action::SetViewport {
                start_utc_ms: 5000,
                end_utc_ms: 8000,
            },
            &mut effects,
        );
        app.viewer
            .apply(daqviewer::action::Action::SetPlayhead(6500), &mut effects);
        app.sync_url();
        assert_eq!(
            app.browser().search(),
            "?day=2027-04-12-putnam&start=5000&end=8000&playhead=6500"
        );
    }

    #[test]
    fn plain_http_share_link_opens_copy_fallback_modal() {
        let browser = env::MemoryBrowserEnv::new(
            "http://192.168.1.50:3000",
            "/",
            "?day=2027-04-12-putnam&start=1000&end=5000&playhead=2500",
        );
        assert!(!browser.is_secure_context());

        let mut app = WebApp::new(browser);
        app.handle_share_link(None);

        let expected =
            "http://192.168.1.50:3000/?day=2027-04-12-putnam&start=1000&end=5000&playhead=2500";
        assert_eq!(app.browser().copied_texts(), vec![expected.to_owned()]);
        assert_eq!(
            app.viewer.overlay,
            Some(daqviewer::ui::overlay::Modal::CopyFallback {
                title: "Share Link".to_owned(),
                text: expected.to_owned(),
            })
        );
    }

    #[test]
    fn secure_origin_share_link_does_not_open_copy_fallback_modal() {
        let browser = env::MemoryBrowserEnv::new(
            "https://daq.purdueelectric.org",
            "/",
            "?day=2027-04-12-putnam&start=1000&end=5000&playhead=2500",
        );
        assert!(browser.is_secure_context());

        let mut app = WebApp::new(browser);
        app.handle_share_link(None);

        assert!(app.browser().copied_texts().is_empty());
        assert_eq!(app.viewer.overlay, None);
    }

    #[test]
    fn settings_persist_and_reload_via_browser_storage() {
        let browser = env::MemoryBrowserEnv::default();
        let mut app = WebApp::new(browser.clone());
        let mut effects = Vec::new();
        app.viewer.apply(
            daqviewer::action::Action::SetTheme(daqviewer::ui::theme::Theme::Dark),
            &mut effects,
        );
        app.viewer
            .apply(daqviewer::action::Action::SetZoomFactor(1.25), &mut effects);
        app.sync_settings();

        let reloaded = WebApp::new(browser);
        assert_eq!(reloaded.viewer.theme, daqviewer::ui::theme::Theme::Dark);
        assert_eq!(reloaded.viewer.zoom_factor, 1.25);
    }
}
