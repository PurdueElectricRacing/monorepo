pub mod color_scale;
pub mod gps_plot;
pub mod line_plot;
pub mod resample;
pub mod scatter_plot;

pub fn draw_playhead_bullseye(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    painter.circle_filled(center, 5.4_f32, color);
    painter.circle_stroke(
        center,
        6.0_f32,
        egui::Stroke::new(1.6_f32, egui::Color32::BLACK),
    );
    painter.circle_stroke(
        center,
        7.2_f32,
        egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
    );
}
