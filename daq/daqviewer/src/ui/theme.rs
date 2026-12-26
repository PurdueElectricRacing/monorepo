use crate::action;

/// Semantic colors shared across plots, cursors, annotations, and fault lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    pub panel_bg: egui::Color32,
    pub plot_bg: egui::Color32,
    pub grid_line: egui::Color32,
    pub axis_text: egui::Color32,
    pub muted_text: egui::Color32,
    pub playhead: egui::Color32,
    pub selection_fill: egui::Color32,
    pub annotation_marker: egui::Color32,
    pub annotation_band: egui::Color32,
    pub fault_info: egui::Color32,
    pub fault_warn: egui::Color32,
    pub fault_error: egui::Color32,
    pub fault_critical: egui::Color32,
    pub traces: [egui::Color32; 8],
}

impl ThemePalette {
    pub const LIGHT: Self = Self {
        panel_bg: egui::Color32::from_rgb(246, 247, 249),
        plot_bg: egui::Color32::from_rgb(255, 255, 255),
        grid_line: egui::Color32::from_rgb(220, 224, 230),
        axis_text: egui::Color32::from_rgb(45, 52, 64),
        muted_text: egui::Color32::from_rgb(107, 114, 128),
        playhead: egui::Color32::from_rgb(200, 30, 30),
        selection_fill: egui::Color32::from_rgba_premultiplied(6, 15, 35, 38),
        annotation_marker: egui::Color32::from_rgb(180, 83, 9),
        annotation_band: egui::Color32::from_rgba_premultiplied(31, 17, 1, 36),
        fault_info: egui::Color32::from_rgb(2, 132, 199),
        fault_warn: egui::Color32::from_rgb(202, 138, 4),
        fault_error: egui::Color32::from_rgb(220, 38, 38),
        fault_critical: egui::Color32::from_rgb(147, 51, 234),
        traces: [
            egui::Color32::from_rgb(29, 78, 216),
            egui::Color32::from_rgb(194, 65, 12),
            egui::Color32::from_rgb(21, 128, 61),
            egui::Color32::from_rgb(126, 34, 206),
            egui::Color32::from_rgb(15, 118, 110),
            egui::Color32::from_rgb(190, 24, 93),
            egui::Color32::from_rgb(161, 98, 7),
            egui::Color32::from_rgb(71, 85, 105),
        ],
    };

    pub const DARK: Self = Self {
        panel_bg: egui::Color32::from_rgb(24, 27, 32),
        plot_bg: egui::Color32::from_rgb(18, 20, 24),
        grid_line: egui::Color32::from_rgb(48, 54, 64),
        axis_text: egui::Color32::from_rgb(226, 232, 240),
        muted_text: egui::Color32::from_rgb(148, 163, 184),
        playhead: egui::Color32::from_rgb(255, 99, 99),
        selection_fill: egui::Color32::from_rgba_premultiplied(18, 31, 47, 48),
        annotation_marker: egui::Color32::from_rgb(251, 191, 36),
        annotation_band: egui::Color32::from_rgba_premultiplied(39, 30, 6, 40),
        fault_info: egui::Color32::from_rgb(56, 189, 248),
        fault_warn: egui::Color32::from_rgb(250, 204, 21),
        fault_error: egui::Color32::from_rgb(248, 113, 113),
        fault_critical: egui::Color32::from_rgb(192, 132, 252),
        traces: [
            egui::Color32::from_rgb(96, 165, 250),
            egui::Color32::from_rgb(251, 146, 60),
            egui::Color32::from_rgb(74, 222, 128),
            egui::Color32::from_rgb(192, 132, 252),
            egui::Color32::from_rgb(45, 212, 191),
            egui::Color32::from_rgb(244, 114, 182),
            egui::Color32::from_rgb(250, 204, 21),
            egui::Color32::from_rgb(148, 163, 184),
        ],
    };

    pub const fn for_theme(theme: action::ThemeKind) -> Self {
        match theme {
            action::ThemeKind::Light => Self::LIGHT,
            action::ThemeKind::Dark => Self::DARK,
        }
    }

    pub const fn trace_color(&self, index: usize) -> egui::Color32 {
        self.traces[index % self.traces.len()]
    }
}

pub fn visuals_for(theme: action::ThemeKind) -> egui::Visuals {
    let palette = ThemePalette::for_theme(theme);
    let mut visuals = match theme {
        action::ThemeKind::Light => egui::Visuals::light(),
        action::ThemeKind::Dark => egui::Visuals::dark(),
    };
    visuals.panel_fill = palette.panel_bg;
    visuals.extreme_bg_color = palette.plot_bg;
    visuals.faint_bg_color = palette.grid_line;
    visuals
}

pub fn apply_theme(ctx: &egui::Context, theme: action::ThemeKind) {
    ctx.set_visuals(visuals_for(theme));
}
