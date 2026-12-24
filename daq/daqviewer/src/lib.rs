pub mod action;
pub mod effect;
pub mod model;
pub mod undo;

#[derive(Debug, Default)]
pub struct ViewerShell;

impl ViewerShell {
    pub fn show(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("DAQ Viewer");
        });
    }
}
