/// Portable Layer 3 telemetry viewer shell shared by native (`daqapp`) and WASM (`daqweb`).
///
/// Kept free of `std::fs`, `daqlive`, and `daqstore` so it compiles unconditionally for both
/// native targets and `wasm32-unknown-unknown`.
#[derive(Debug, Default)]
pub struct ViewerShell;

impl ViewerShell {
    /// Renders the viewer UI into the given `egui::Context`.
    pub fn show(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("DAQ Viewer");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::ViewerShell;

    #[test]
    fn renders_headless_frame() {
        let mut viewer = ViewerShell;
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            viewer.show(ctx);
        });
    }
}
