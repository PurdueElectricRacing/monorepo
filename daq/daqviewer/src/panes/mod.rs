pub mod color_scale;
pub mod gps_plot;
pub mod line_plot;
pub mod resample;
pub mod scatter_plot;

pub const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;

const BULLSEYE_FILL_RADIUS: f32 = 5.4;
const BULLSEYE_INNER_RING_RADIUS: f32 = 6.0;
const BULLSEYE_INNER_RING_WIDTH: f32 = 1.6;
const BULLSEYE_OUTER_RING_RADIUS: f32 = 7.2;
const BULLSEYE_OUTER_RING_WIDTH: f32 = 1.2;

pub fn show_options_menu(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::containers::menu::MenuButton::new("…")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, add_contents);
}

pub fn draw_playhead_bullseye(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    painter.circle_filled(center, BULLSEYE_FILL_RADIUS, color);
    painter.circle_stroke(
        center,
        BULLSEYE_INNER_RING_RADIUS,
        egui::Stroke::new(BULLSEYE_INNER_RING_WIDTH, egui::Color32::BLACK),
    );
    painter.circle_stroke(
        center,
        BULLSEYE_OUTER_RING_RADIUS,
        egui::Stroke::new(BULLSEYE_OUTER_RING_WIDTH, egui::Color32::WHITE),
    );
}
