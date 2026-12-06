use crate::ui;

pub const NUM_MODULES: usize = 5;
pub const CHIPS_PER_MODULE: usize = 2;
pub const NUM_CHIPS: usize = NUM_MODULES * CHIPS_PER_MODULE;

pub const CELLS_CHIP_0: usize = 16;
pub const CELLS_CHIP_1: usize = 13;
pub const CELLS_PER_MODULE: usize = CELLS_CHIP_0 + CELLS_CHIP_1;

pub const CELL_THERMS_PER_CHIP: usize = 9;
pub const BOARD_THERMS_PER_CHIP: usize = 1;
pub const CELL_THERMS_PER_MODULE: usize = CHIPS_PER_MODULE * CELL_THERMS_PER_CHIP;
pub const BOARD_THERMS_PER_MODULE: usize = CHIPS_PER_MODULE * BOARD_THERMS_PER_CHIP;
pub const THERMISTORS_PER_MODULE: usize = CELL_THERMS_PER_MODULE + BOARD_THERMS_PER_MODULE;

const PEC_SIGNALS: [&str; 10] = [
    "RDCV_0_PEC",
    "RDCV_1_PEC",
    "RDCV_2_PEC",
    "RDCV_3_PEC",
    "RDCV_4_PEC",
    "RDCV_5_PEC",
    "RDAUX_0_PEC",
    "RDAUX_1_PEC",
    "RDAUX_2_PEC",
    "RDAUX_3_PEC",
];

pub const STALE_TIMEOUT_SECONDS: u64 = 1;

pub const HUE_RED: f64 = 0.0;
pub const HUE_AMBER: f64 = 45.0;
pub const HUE_GREEN: f64 = 120.0;

fn bms_state_color(label: &str, theme: &ui::theme::ThemeColors) -> eframe::egui::Color32 {
    match label {
        "READ_LOOP" => theme.success_color(),
        "CONNECTING" | "RECOVERING" => theme.warning_color(),
        _ => theme.error_color(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct BmsStatusSummary {
    pub bms_state: Option<String>,
    pub break_detected: Option<bool>,
    pub break_index: Option<usize>,
    pub live_pecs: [bool; PEC_SIGNALS.len()],
    pub window_pec_error_frames: usize,
    pub window_pec_counts: [usize; PEC_SIGNALS.len()],
}

impl BmsStatusSummary {
    pub fn any_live_pec_err(&self) -> bool {
        self.live_pecs.iter().any(|&err| err)
    }

    pub fn active_break(&self, stale: bool) -> Option<usize> {
        (!stale && self.break_detected == Some(true))
            .then_some(self.break_index)
            .flatten()
    }
}

pub fn bms_status_summary(
    frames: &[daqcore::frame::ParsedFrame],
) -> (BmsStatusSummary, Option<daqcore::time::Time>) {
    let mut summary = BmsStatusSummary::default();
    let mut last_update = None;

    for frame in frames.iter().rev() {
        let Some(decoded) = frame.decoded.as_ref().filter(|d| d.name() == "bms_status") else {
            continue;
        };

        let is_latest = last_update.is_none();
        if is_latest {
            last_update = Some(frame.timestamp);
            summary.bms_state = decoded.signal("bms_state").map(|sig| {
                sig.enum_label()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("UNKNOWN ({})", sig.int_rounded()))
            });
            summary.break_detected = decoded
                .signal("is_isospi_break_detected")
                .map(daqcore::superdbc::decode::DecodedSignalValue::as_bool);
            if summary.break_detected == Some(true) {
                summary.break_index = decoded
                    .signal("isospi_break_index")
                    .and_then(|sig| usize::try_from(sig.int_rounded()).ok());
            }
        }

        let mut frame_has_pec_err = false;
        for (idx, sig_name) in PEC_SIGNALS.iter().enumerate() {
            if decoded
                .signal(sig_name)
                .is_some_and(daqcore::superdbc::decode::DecodedSignalValue::as_bool)
            {
                summary.live_pecs[idx] |= is_latest;
                summary.window_pec_counts[idx] += 1;
                frame_has_pec_err = true;
            }
        }
        if frame_has_pec_err {
            summary.window_pec_error_frames += 1;
        }
    }

    (summary, last_update)
}

fn break_routing_tooltip(break_index: usize) -> String {
    if break_index > NUM_CHIPS {
        return format!("Reported break index: {break_index}");
    }
    let ccw = match break_index {
        0 => "0 chips".to_string(),
        n => format!("{n} chips (Chips 0..{})", n - 1),
    };
    let cw = match NUM_CHIPS - break_index {
        0 => "0 chips".to_string(),
        n => format!("{n} chips (Chips {break_index}..{})", NUM_CHIPS - 1),
    };
    format!("Link {break_index} open\nCCW: {ccw}\nCW: {cw}")
}

fn pec_tooltip(status: &BmsStatusSummary) -> String {
    let mut lines = vec![
        format!(
            "PEC Error Frames in Window: {}",
            status.window_pec_error_frames
        ),
        String::new(),
    ];
    for (idx, name) in PEC_SIGNALS.iter().enumerate() {
        let live = if status.live_pecs[idx] { "ERR" } else { "OK" };
        lines.push(format!(
            "{name}: {live} (window: {})",
            status.window_pec_counts[idx]
        ));
    }
    lines.join("\n")
}

pub fn sample_age(
    last_update: Option<daqcore::time::Time>,
    view_time: daqcore::time::Time,
) -> (bool, f64) {
    let elapsed = last_update
        .map(|t| view_time.secs(t).max(0.0))
        .unwrap_or(f64::INFINITY);
    (elapsed > STALE_TIMEOUT_SECONDS as f64, elapsed)
}

fn status_pill(
    ui: &mut eframe::egui::Ui,
    color: eframe::egui::Color32,
    show_dot: bool,
    text: &str,
) -> eframe::egui::Response {
    let bg = eframe::egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30);
    eframe::egui::Frame::NONE
        .fill(bg)
        .stroke(eframe::egui::Stroke::new(
            1.0_f32,
            color.linear_multiply(0.5),
        ))
        .inner_margin(eframe::egui::Margin::symmetric(10, 6))
        .corner_radius(eframe::egui::CornerRadius::same(4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if show_dot {
                    let (rect, _) = ui.allocate_exact_size(
                        eframe::egui::Vec2::splat(8.0),
                        eframe::egui::Sense::hover(),
                    );
                    ui.painter().circle_filled(rect.center(), 4.0, color);
                    ui.add_space(4.0);
                }
                ui.colored_label(color, text);
            });
        })
        .response
}

pub fn status_header(
    ui: &mut eframe::egui::Ui,
    theme: &ui::theme::ThemeColors,
    stale: bool,
    elapsed: f64,
    status: &BmsStatusSummary,
) {
    let muted = theme.text_color().linear_multiply(0.45);

    ui.horizontal_wrapped(|ui| {
        let (fresh_color, fresh_text) = if stale {
            let text = if elapsed.is_finite() {
                format!("No data — last message {elapsed:.1} s ago")
            } else {
                "No data".to_string()
            };
            (theme.warning_color(), text)
        } else {
            (
                theme.success_color(),
                format!("Live — last message {elapsed:.1} s ago"),
            )
        };
        status_pill(ui, fresh_color, true, &fresh_text);

        let (state_color, state_text) = match status.bms_state.as_deref().filter(|_| !stale) {
            Some(label) => (
                bms_state_color(label, theme),
                format!("BMS: {}", label.replace('_', " ")),
            ),
            None => (muted, "BMS: —".to_string()),
        };
        status_pill(ui, state_color, false, &state_text);

        match status.break_detected.filter(|_| !stale) {
            Some(true) => {
                let text = match status.break_index {
                    Some(idx) => format!("isoSPI: BREAK @ Link {idx}"),
                    None => "isoSPI: BREAK".to_string(),
                };
                let resp = status_pill(ui, theme.warning_color(), false, &text);
                if let Some(idx) = status.break_index {
                    resp.on_hover_text(break_routing_tooltip(idx));
                }
            }
            Some(false) => {
                status_pill(ui, theme.success_color(), false, "isoSPI: OK").on_hover_text(format!(
                    "Intact — all {NUM_CHIPS} chips reachable in CCW direction"
                ));
            }
            None => {
                status_pill(ui, muted, false, "isoSPI: —");
            }
        }

        let (pec_color, pec_text) = match (
            !stale && status.bms_state.is_some(),
            status.any_live_pec_err(),
            status.window_pec_error_frames,
        ) {
            (true, true, n) => (theme.error_color(), format!("PEC: ERR ({n} in window)")),
            (true, false, n) if n > 0 => {
                (theme.warning_color(), format!("PEC: OK ({n} in window)"))
            }
            (true, false, _) => (theme.success_color(), "PEC: OK".to_string()),
            (false, _, n) if n > 0 => (theme.warning_color(), format!("PEC: — ({n} in window)")),
            (false, _, _) => (muted, "PEC: —".to_string()),
        };
        status_pill(ui, pec_color, false, &pec_text).on_hover_text(pec_tooltip(status));
    });
}

pub fn isospi_break_divider(
    ui: &mut eframe::egui::Ui,
    theme: &ui::theme::ThemeColors,
    break_index: usize,
) {
    let color = theme.warning_color();
    let dir_hint = match break_index {
        0 => "CW below",
        1..NUM_CHIPS => "CCW above | CW below",
        _ => "CCW above",
    };
    let label = format!("isoSPI BREAK @ Link {break_index} — {dir_hint}");

    let (rect, resp) = ui.allocate_exact_size(
        eframe::egui::vec2(ui.available_width().max(1.0), 20.0),
        eframe::egui::Sense::hover(),
    );

    let painter = ui.painter();
    let galley = painter.layout_no_wrap(label, eframe::egui::FontId::proportional(10.0), color);
    let badge_size = eframe::egui::vec2(galley.size().x + 16.0, (galley.size().y + 4.0).min(20.0));
    let badge_rect = eframe::egui::Rect::from_center_size(rect.center(), badge_size);

    let stroke = eframe::egui::Stroke::new(1.0_f32, color.linear_multiply(0.65));
    let y = rect.center().y;
    for (x0, x1) in [
        (rect.left(), badge_rect.left() - 6.0),
        (badge_rect.right() + 6.0, rect.right()),
    ] {
        if x1 > x0 {
            painter.line_segment(
                [eframe::egui::pos2(x0, y), eframe::egui::pos2(x1, y)],
                stroke,
            );
        }
    }

    let bg = eframe::egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 32);
    painter.rect_filled(badge_rect, 4.0, bg);
    painter.rect_stroke(badge_rect, 4.0, stroke, eframe::egui::StrokeKind::Inside);
    painter.galley(badge_rect.center() - galley.size() * 0.5, galley, color);

    resp.on_hover_text(break_routing_tooltip(break_index));
}

pub fn stat_card(
    ui: &mut eframe::egui::Ui,
    theme: &ui::theme::ThemeColors,
    label: &str,
    value: Option<f64>,
    unit: &str,
    stale: bool,
    override_color: Option<eframe::egui::Color32>,
) {
    eframe::egui::Frame::NONE
        .fill(theme.panel_color())
        .stroke(eframe::egui::Stroke::new(1.0_f32, theme.accent_color()))
        .inner_margin(eframe::egui::Margin::same(10))
        .corner_radius(eframe::egui::CornerRadius::same(4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                ui.label(
                    eframe::egui::RichText::new(label)
                        .size(10.0)
                        .color(theme.text_color().linear_multiply(0.5)),
                );
                ui.add_space(2.0);
                let val_color = override_color.unwrap_or(theme.info_color());
                if stale {
                    ui.label(
                        eframe::egui::RichText::new("—")
                            .size(20.0)
                            .color(theme.text_color().linear_multiply(0.25)),
                    );
                } else {
                    let text = if let Some(value) = value {
                        format!("{value:.2}")
                    } else {
                        "—".to_string()
                    };

                    ui.label(
                        eframe::egui::RichText::new(text)
                            .size(20.0)
                            .color(val_color),
                    );
                    ui.label(
                        eframe::egui::RichText::new(unit)
                            .size(10.0)
                            .color(theme.text_color().linear_multiply(0.4)),
                    );
                }
            });
        });
}

/// Keep unavailable projection values distinct from a measured zero.
pub fn reading(value: Option<f64>, precision: usize) -> String {
    if let Some(value) = value {
        format!("{value:.precision$}")
    } else {
        "—".into()
    }
}
