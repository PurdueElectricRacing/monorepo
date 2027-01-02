pub mod deep_link;
pub mod env;
pub mod http_client;

use std::{mem, num};

const MAX_TILE_ENTRIES: num::NonZeroUsize = num::NonZeroUsize::new(512).expect("non-zero");
const MAX_UNDO_DEPTH: num::NonZeroUsize = num::NonZeroUsize::new(64).expect("non-zero");
const SETTINGS_STORAGE_KEY: &str = "per_daqweb_settings_v1";
const URL_SYNC_MIN_INTERVAL_SECS: f64 = 0.5;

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
    pathname: String,
    last_synced_link: deep_link::DeepLink,
    last_url_sync_secs: Option<f64>,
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
        let pathname = browser.pathname();
        let last_synced_link = deep_link::DeepLink::from_viewer(&viewer);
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
            pathname,
            last_synced_link,
            last_url_sync_secs: None,
            last_saved_settings,
        }
    }

    pub fn browser(&self) -> &E {
        &self.browser
    }

    pub fn share_url(&self) -> String {
        deep_link::DeepLink::from_viewer(&self.viewer)
            .build_share_url(&self.browser.origin_url(), &self.pathname)
    }

    pub fn sync_url(&mut self, ctx: &egui::Context) {
        let current = deep_link::DeepLink::from_viewer(&self.viewer);
        if current == self.last_synced_link {
            return;
        }
        let now_secs = ctx.input(|input| input.time);
        if let Some(last) = self.last_url_sync_secs {
            let elapsed = now_secs - last;
            if elapsed < URL_SYNC_MIN_INTERVAL_SECS {
                // Schedule a single deferred wakeup so the final settled URL lands after drags or playback.
                ctx.request_repaint_after_secs((URL_SYNC_MIN_INTERVAL_SECS - elapsed) as f32);
                return;
            }
        }
        let next_url = current.build_relative_url(&self.pathname);
        self.browser.replace_url(&next_url);
        self.last_synced_link = current;
        self.last_url_sync_secs = Some(now_secs);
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

    pub fn handle_share_link(&mut self, ctx: &egui::Context) {
        let url = self.share_url();
        if self.browser.is_secure_context() {
            ctx.copy_text(url);
            return;
        }

        // Plain HTTP bare-IP origins cannot use navigator.clipboard; attempt legacy execCommand
        // copy as best effort and still show the pre-selected copy modal so Ctrl+C/Cmd+C works.
        self.browser.copy_text_fallback(&url);
        self.viewer.apply(
            daqviewer::action::Action::OpenOverlay(daqviewer::ui::overlay::Modal::CopyFallback {
                title: "Share Link".to_owned(),
                text: url,
            }),
            &mut self.effects,
        );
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
                daqviewer::effect::Effect::CopyShareUrl => self.handle_share_link(ctx),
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
        self.sync_url(ui.ctx());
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
