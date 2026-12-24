#[derive(Debug, Default)]
pub struct WebApp {
    viewer: daqviewer::model::ViewerModel,
    custom_host: daqviewer::host::NoopPaneHost,
    effects: Vec<daqviewer::effect::Effect>,
}

impl eframe::App for WebApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.viewer
            .show(ctx, &mut self.custom_host, &mut self.effects);
        // HTTP effect execution and BrowserEnv wiring land in M2.10.
        self.effects.clear();
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use crate::WebApp;
    use wasm_bindgen::JsCast as _;

    /// Mounts `daqweb` onto the `<canvas>` element identified by `canvas_id`.
    #[wasm_bindgen::prelude::wasm_bindgen]
    pub async fn start(canvas_id: &str) -> Result<(), wasm_bindgen::JsValue> {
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
                Box::new(|_cc| Ok(Box::new(WebApp::default()))),
            )
            .await
    }
}
