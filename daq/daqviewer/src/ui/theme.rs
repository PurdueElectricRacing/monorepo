const ITEM_SPACING: egui::Vec2 = egui::vec2(5.0, 3.0);
const BUTTON_PADDING: egui::Vec2 = egui::vec2(5.0, 2.0);
const WINDOW_MARGIN: i8 = 6;
const INDENT_WIDTH: f32 = 12.0;
const WINDOW_CORNER_RADIUS: u8 = 4;
const WIDGET_CORNER_RADIUS: u8 = 3;
const STROKE_WIDTH: f32 = 1.0;
const HOVER_BORDER_ALPHA: f32 = 0.65;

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
        let (egui_theme, mut visuals) = match self {
            Self::Light => (egui::Theme::Light, egui::Visuals::light()),
            Self::Dark => (egui::Theme::Dark, egui::Visuals::dark()),
        };

        let border_stroke = egui::Stroke::new(STROKE_WIDTH, palette.grid_line);
        let text_stroke = egui::Stroke::new(STROKE_WIDTH, palette.axis_text);
        let accent_stroke = egui::Stroke::new(STROKE_WIDTH, palette.accent);
        let hover_stroke = egui::Stroke::new(
            STROKE_WIDTH,
            palette.accent.gamma_multiply(HOVER_BORDER_ALPHA),
        );
        let widget_radius = egui::CornerRadius::same(WIDGET_CORNER_RADIUS);

        visuals.window_fill = palette.panel_bg;
        visuals.panel_fill = palette.panel_bg;
        visuals.faint_bg_color = palette.faint_bg;
        visuals.extreme_bg_color = palette.plot_bg;
        visuals.code.bg_color = palette.plot_bg;
        visuals.text_edit_bg_color = Some(palette.plot_bg);
        visuals.override_text_color = Some(palette.axis_text);
        visuals.hyperlink_color = palette.accent;
        visuals.warn_fg_color = palette.fault_warn;
        visuals.error_fg_color = palette.fault_error;
        visuals.selection.bg_fill = palette.selection_bg;
        visuals.selection.stroke = accent_stroke;
        visuals.window_stroke = border_stroke;
        visuals.window_corner_radius = egui::CornerRadius::same(WINDOW_CORNER_RADIUS);

        visuals.widgets.noninteractive.bg_fill = palette.panel_bg;
        visuals.widgets.noninteractive.weak_bg_fill = palette.panel_bg;
        visuals.widgets.noninteractive.fg_stroke = text_stroke;
        visuals.widgets.noninteractive.bg_stroke = border_stroke;
        visuals.widgets.noninteractive.corner_radius = widget_radius;

        visuals.widgets.inactive.bg_fill = palette.button_fill;
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        visuals.widgets.inactive.fg_stroke = text_stroke;
        visuals.widgets.inactive.bg_stroke = border_stroke;
        visuals.widgets.inactive.corner_radius = widget_radius;

        visuals.widgets.hovered.bg_fill = palette.button_hover;
        visuals.widgets.hovered.weak_bg_fill = palette.button_hover;
        visuals.widgets.hovered.fg_stroke = text_stroke;
        visuals.widgets.hovered.bg_stroke = hover_stroke;
        visuals.widgets.hovered.corner_radius = widget_radius;

        visuals.widgets.active.bg_fill = palette.button_hover;
        visuals.widgets.active.weak_bg_fill = palette.button_hover;
        visuals.widgets.active.fg_stroke = text_stroke;
        visuals.widgets.active.bg_stroke = accent_stroke;
        visuals.widgets.active.corner_radius = widget_radius;

        visuals.widgets.open.bg_fill = palette.button_hover;
        visuals.widgets.open.weak_bg_fill = palette.button_hover;
        visuals.widgets.open.fg_stroke = text_stroke;
        visuals.widgets.open.bg_stroke = border_stroke;
        visuals.widgets.open.corner_radius = widget_radius;

        ctx.set_theme(egui_theme);
        ctx.style_mut_of(egui_theme, |style| {
            style.spacing.item_spacing = ITEM_SPACING;
            style.spacing.button_padding = BUTTON_PADDING;
            style.spacing.window_margin = egui::Margin::same(WINDOW_MARGIN);
            style.spacing.indent = INDENT_WIDTH;
            style.visuals = visuals;
        });
    }
}

/// Semantic colors shared across plots, cursors, annotations, and fault lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub panel_bg: egui::Color32,
    pub faint_bg: egui::Color32,
    pub plot_bg: egui::Color32,
    pub grid_line: egui::Color32,
    pub axis_text: egui::Color32,
    pub muted_text: egui::Color32,
    pub accent: egui::Color32,
    pub button_fill: egui::Color32,
    pub button_hover: egui::Color32,
    pub selection_bg: egui::Color32,
    pub playhead: egui::Color32,
    pub selection_fill: egui::Color32,
    pub annotation_marker: egui::Color32,
    pub annotation_band: egui::Color32,
    pub success: egui::Color32,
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
    faint_bg: egui::Color32::from_rgb(241, 245, 249),
    plot_bg: egui::Color32::from_rgb(255, 255, 255),
    grid_line: egui::Color32::from_rgb(226, 232, 240),
    axis_text: egui::Color32::from_rgb(15, 23, 42),
    muted_text: egui::Color32::from_rgb(100, 116, 139),
    accent: egui::Color32::from_rgb(37, 99, 235),
    button_fill: egui::Color32::from_rgb(241, 245, 249),
    button_hover: egui::Color32::from_rgb(226, 232, 240),
    selection_bg: egui::Color32::from_rgba_premultiplied(7, 18, 42, 46),
    playhead: egui::Color32::from_rgb(192, 38, 211),
    selection_fill: egui::Color32::from_rgba_premultiplied(6, 15, 35, 38),
    annotation_marker: egui::Color32::from_rgb(180, 83, 9),
    annotation_band: egui::Color32::from_rgba_premultiplied(31, 17, 1, 36),
    success: egui::Color32::from_rgb(22, 163, 74),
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
    faint_bg: egui::Color32::from_rgb(22, 27, 37),
    plot_bg: egui::Color32::from_rgb(13, 16, 23),
    grid_line: egui::Color32::from_rgb(35, 42, 56),
    axis_text: egui::Color32::from_rgb(230, 237, 243),
    muted_text: egui::Color32::from_rgb(125, 133, 144),
    accent: egui::Color32::from_rgb(56, 189, 248),
    button_fill: egui::Color32::from_rgb(28, 34, 48),
    button_hover: egui::Color32::from_rgb(40, 48, 68),
    selection_bg: egui::Color32::from_rgba_premultiplied(16, 53, 69, 71),
    playhead: egui::Color32::from_rgb(232, 121, 249),
    selection_fill: egui::Color32::from_rgba_premultiplied(18, 31, 47, 48),
    annotation_marker: egui::Color32::from_rgb(251, 191, 36),
    annotation_band: egui::Color32::from_rgba_premultiplied(39, 30, 6, 40),
    success: egui::Color32::from_rgb(74, 222, 128),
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
