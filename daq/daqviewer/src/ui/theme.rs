#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    pub const fn palette(self) -> &'static Palette {
        match self {
            Self::Light => &LIGHT,
            Self::Dark => &DARK,
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        let palette = self.palette();
        let (egui_theme, mut visuals, is_light) = match self {
            Self::Light => (egui::Theme::Light, egui::Visuals::light(), true),
            Self::Dark => (egui::Theme::Dark, egui::Visuals::dark(), false),
        };

        visuals.window_fill = palette.panel_bg;
        visuals.panel_fill = palette.panel_bg;
        visuals.faint_bg_color = if is_light {
            egui::Color32::from_rgb(241, 245, 249)
        } else {
            palette.panel_bg.gamma_multiply(1.12)
        };
        visuals.extreme_bg_color = palette.plot_bg;
        visuals.code_bg_color = palette.plot_bg;
        visuals.text_edit_bg_color = Some(palette.plot_bg);
        visuals.override_text_color = Some(palette.axis_text);
        visuals.hyperlink_color = palette.accent;
        visuals.warn_fg_color = palette.fault_warn;
        visuals.error_fg_color = palette.fault_error;
        visuals.selection.bg_fill =
            palette
                .accent
                .gamma_multiply(if is_light { 0.18_f32 } else { 0.28_f32 });
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, palette.accent);
        visuals.window_stroke = egui::Stroke::new(1.0_f32, palette.grid_line);
        visuals.window_corner_radius = egui::CornerRadius::same(4);

        let cr = egui::CornerRadius::same(3);
        visuals.widgets.noninteractive.bg_fill = palette.panel_bg;
        visuals.widgets.noninteractive.weak_bg_fill = palette.panel_bg;
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, palette.axis_text);
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, palette.grid_line);
        visuals.widgets.noninteractive.corner_radius = cr;

        visuals.widgets.inactive.bg_fill = palette.button_fill;
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, palette.axis_text);
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, palette.grid_line);
        visuals.widgets.inactive.corner_radius = cr;

        visuals.widgets.hovered.bg_fill = palette.button_hover;
        visuals.widgets.hovered.weak_bg_fill = palette.button_hover;
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, palette.axis_text);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, palette.accent.gamma_multiply(0.65_f32));
        visuals.widgets.hovered.corner_radius = cr;

        visuals.widgets.active.bg_fill = palette.button_hover;
        visuals.widgets.active.weak_bg_fill = palette.button_hover;
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, palette.axis_text);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, palette.accent);
        visuals.widgets.active.corner_radius = cr;

        visuals.widgets.open.bg_fill = palette.button_hover;
        visuals.widgets.open.weak_bg_fill = palette.button_hover;
        visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, palette.axis_text);
        visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, palette.grid_line);
        visuals.widgets.open.corner_radius = cr;

        ctx.set_theme(egui_theme);
        ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(5.0, 3.0);
            style.spacing.button_padding = egui::vec2(5.0, 2.0);
            style.spacing.window_margin = egui::Margin::same(6);
            style.spacing.indent = 12.0;
            style.visuals = visuals;
        });
    }
}

/// Semantic colors shared across plots, cursors, annotations, and fault lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub panel_bg: egui::Color32,
    pub plot_bg: egui::Color32,
    pub grid_line: egui::Color32,
    pub axis_text: egui::Color32,
    pub muted_text: egui::Color32,
    pub accent: egui::Color32,
    pub button_fill: egui::Color32,
    pub button_hover: egui::Color32,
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

impl Palette {
    pub const fn trace_color(&self, index: usize) -> egui::Color32 {
        self.traces[index % self.traces.len()]
    }
}

const LIGHT: Palette = Palette {
    panel_bg: egui::Color32::from_rgb(248, 250, 252),
    plot_bg: egui::Color32::from_rgb(255, 255, 255),
    grid_line: egui::Color32::from_rgb(226, 232, 240),
    axis_text: egui::Color32::from_rgb(15, 23, 42),
    muted_text: egui::Color32::from_rgb(100, 116, 139),
    accent: egui::Color32::from_rgb(37, 99, 235),
    button_fill: egui::Color32::from_rgb(241, 245, 249),
    button_hover: egui::Color32::from_rgb(226, 232, 240),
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

const DARK: Palette = Palette {
    panel_bg: egui::Color32::from_rgb(19, 23, 32),
    plot_bg: egui::Color32::from_rgb(13, 16, 23),
    grid_line: egui::Color32::from_rgb(35, 42, 56),
    axis_text: egui::Color32::from_rgb(230, 237, 243),
    muted_text: egui::Color32::from_rgb(125, 133, 144),
    accent: egui::Color32::from_rgb(56, 189, 248),
    button_fill: egui::Color32::from_rgb(28, 34, 48),
    button_hover: egui::Color32::from_rgb(40, 48, 68),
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
