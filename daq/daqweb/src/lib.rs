use daqviewer::ViewerShell;

/// Layer 4 browser shell hosting [`ViewerShell`] inside `eframe`.
#[derive(Debug, Default)]
pub struct WebApp {
    viewer: ViewerShell,
}

impl eframe::App for WebApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.viewer.show(ctx);
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    use super::WebApp;

    /// Mounts `daqweb` onto the `<canvas>` element identified by `canvas_id`.
    #[wasm_bindgen]
    pub fn start(canvas_id: &str) -> Result<(), JsValue> {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| JsValue::from_str("missing browser window/document"))?;
        let canvas = document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| JsValue::from_str("canvas element not found"))?
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .map_err(|_| JsValue::from_str("element is not an HtmlCanvasElement"))?;

        let web_options = eframe::WebOptions::default();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = eframe::WebRunner::new()
                .start(
                    canvas,
                    web_options,
                    Box::new(|_cc| Ok(Box::new(WebApp::default()))),
                )
                .await;
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::WebApp;

    #[test]
    fn constructs_default_web_app() {
        let mut app = WebApp::default();
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            app.viewer.show(ctx);
        });
    }
}
