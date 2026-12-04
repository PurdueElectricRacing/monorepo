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

pub const RDCV_CMD_COUNT: usize = 6;
pub const RDAUX_CMD_COUNT: usize = 4;

const RDCV_PEC_SIGNALS: [&str; RDCV_CMD_COUNT] = [
    "RDCV_0_PEC",
    "RDCV_1_PEC",
    "RDCV_2_PEC",
    "RDCV_3_PEC",
    "RDCV_4_PEC",
    "RDCV_5_PEC",
];

const RDAUX_PEC_SIGNALS: [&str; RDAUX_CMD_COUNT] =
    ["RDAUX_0_PEC", "RDAUX_1_PEC", "RDAUX_2_PEC", "RDAUX_3_PEC"];

pub const STALE_TIMEOUT_SECONDS: u64 = 1;

pub const HUE_RED: f64 = 0.0;
pub const HUE_AMBER: f64 = 45.0;
pub const HUE_GREEN: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BmsState {
    Connecting,
    ReadLoop,
    Recovering,
    Fatal,
    Unknown(i128),
}

impl BmsState {
    pub fn from_signal(signal: &daqcore::superdbc::decode::DecodedSignalValue) -> Self {
        if let Some(label) = signal.enum_label() {
            match label {
                "CONNECTING" => return Self::Connecting,
                "READ_LOOP" => return Self::ReadLoop,
                "RECOVERING" => return Self::Recovering,
                "FATAL" => return Self::Fatal,
                _ => {}
            }
        }

        match signal.int_rounded() {
            0 => Self::Connecting,
            1 => Self::ReadLoop,
            2 => Self::Recovering,
            3 => Self::Fatal,
            other => Self::Unknown(other),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Connecting => "CONNECTING".to_string(),
            Self::ReadLoop => "READ LOOP".to_string(),
            Self::Recovering => "RECOVERING".to_string(),
            Self::Fatal => "FATAL".to_string(),
            Self::Unknown(raw) => format!("UNKNOWN ({raw})"),
        }
    }

    pub fn color(self, theme: &ui::theme::ThemeColors) -> eframe::egui::Color32 {
        match self {
            Self::ReadLoop => theme.success_color(),
            Self::Connecting | Self::Recovering => theme.warning_color(),
            Self::Fatal | Self::Unknown(_) => theme.error_color(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BmsStatusSummary {
    pub bms_state: Option<BmsState>,
    pub break_detected: Option<bool>,
    pub break_index: Option<usize>,
    pub live_rdcv_pecs: [bool; RDCV_CMD_COUNT],
    pub live_rdaux_pecs: [bool; RDAUX_CMD_COUNT],
    pub window_pec_error_frames: usize,
    pub window_rdcv_pec_counts: [usize; RDCV_CMD_COUNT],
    pub window_rdaux_pec_counts: [usize; RDAUX_CMD_COUNT],
}

impl BmsStatusSummary {
    pub fn any_live_pec_err(&self) -> bool {
        self.live_rdcv_pecs.iter().any(|&err| err) || self.live_rdaux_pecs.iter().any(|&err| err)
    }

    pub fn active_break(&self, stale: bool) -> Option<usize> {
        if stale || self.break_detected != Some(true) {
            return None;
        }
        self.break_index
    }
}

pub fn signal_bool(signal: &daqcore::superdbc::decode::DecodedSignalValue) -> bool {
    match signal.raw() {
        daqcore::superdbc::message::RawValue::Integer(value) => value != 0,
        daqcore::superdbc::message::RawValue::Float32(_) => signal.physical() > 0.5,
    }
}

pub fn bms_status_summary(
    frames: &[daqcore::frame::ParsedFrame],
) -> (BmsStatusSummary, Option<daqcore::time::Time>) {
    let mut summary = BmsStatusSummary::default();
    let mut last_update = None;

    for frame in frames.iter().rev() {
        let Some(decoded) = &frame.decoded else {
            continue;
        };
        if decoded.name() != "bms_status" {
            continue;
        }

        let is_latest = last_update.is_none();
        if is_latest {
            last_update = Some(frame.timestamp);
            summary.bms_state = decoded.signal("bms_state").map(BmsState::from_signal);
            summary.break_detected = decoded.signal("is_isospi_break_detected").map(signal_bool);
            if summary.break_detected == Some(true) {
                summary.break_index = decoded
                    .signal("isospi_break_index")
                    .and_then(|sig| usize::try_from(sig.int_rounded()).ok());
            }
        }

        let mut frame_has_pec_err = false;
        for (idx, sig_name) in RDCV_PEC_SIGNALS.iter().enumerate() {
            if decoded.signal(sig_name).is_some_and(signal_bool) {
                if is_latest {
                    summary.live_rdcv_pecs[idx] = true;
                }
                summary.window_rdcv_pec_counts[idx] += 1;
                frame_has_pec_err = true;
            }
        }
        for (idx, sig_name) in RDAUX_PEC_SIGNALS.iter().enumerate() {
            if decoded.signal(sig_name).is_some_and(signal_bool) {
                if is_latest {
                    summary.live_rdaux_pecs[idx] = true;
                }
                summary.window_rdaux_pec_counts[idx] += 1;
                frame_has_pec_err = true;
            }
        }
        if frame_has_pec_err {
            summary.window_pec_error_frames += 1;
        }
    }

    (summary, last_update)
}

pub fn break_location_label(break_index: usize) -> String {
    if break_index == 0 {
        "ABOX ↔ Mod 0".to_string()
    } else if break_index < NUM_CHIPS && break_index % CHIPS_PER_MODULE == 1 {
        format!("Mod {} Chip 0 ↔ Chip 1", break_index / CHIPS_PER_MODULE)
    } else if break_index < NUM_CHIPS {
        let mod_idx = break_index / CHIPS_PER_MODULE;
        format!("Mod {} ↔ Mod {}", mod_idx - 1, mod_idx)
    } else if break_index == NUM_CHIPS {
        format!("Mod {} ↔ ABOX", NUM_MODULES - 1)
    } else {
        format!("Link {break_index}")
    }
}

fn break_routing_tooltip(break_index: usize) -> String {
    let loc = break_location_label(break_index);
    if break_index == 0 {
        format!(
            "Link 0 open ({loc})\nCCW: 0 chips\nCW: {NUM_CHIPS} chips (Chips 0..{})",
            NUM_CHIPS - 1
        )
    } else if break_index < NUM_CHIPS {
        let cw_count = NUM_CHIPS - break_index;
        format!(
            "Link {break_index} open ({loc})\nCCW: {break_index} chips (Chips 0..{})\nCW: {cw_count} chips (Chips {break_index}..{})",
            break_index - 1,
            NUM_CHIPS - 1
        )
    } else if break_index == NUM_CHIPS {
        format!(
            "Link {break_index} open ({loc})\nCCW: {NUM_CHIPS} chips (Chips 0..{})\nCW: 0 chips",
            NUM_CHIPS - 1
        )
    } else {
        format!("Reported break index: {break_index}")
    }
}

fn pec_tooltip(status: &BmsStatusSummary) -> String {
    let mut lines = Vec::with_capacity(3 + RDCV_CMD_COUNT + RDAUX_CMD_COUNT);
    lines.push(format!(
        "PEC Error Frames in Window: {}",
        status.window_pec_error_frames
    ));
    lines.push(String::new());
    for (idx, name) in RDCV_PEC_SIGNALS.iter().enumerate() {
        let live = if status.live_rdcv_pecs[idx] {
            "ERR"
        } else {
            "OK"
        };
        lines.push(format!(
            "{name}: {live} (window: {})",
            status.window_rdcv_pec_counts[idx]
        ));
    }
    for (idx, name) in RDAUX_PEC_SIGNALS.iter().enumerate() {
        let live = if status.live_rdaux_pecs[idx] {
            "ERR"
        } else {
            "OK"
        };
        lines.push(format!(
            "{name}: {live} (window: {})",
            status.window_rdaux_pec_counts[idx]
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

        let (state_color, state_text) = match status.bms_state.filter(|_| !stale) {
            Some(state) => (state.color(theme), format!("BMS: {}", state.label())),
            None => (muted, "BMS: —".to_string()),
        };
        status_pill(ui, state_color, false, &state_text);

        match status.break_detected.filter(|_| !stale) {
            Some(true) => {
                let text = match status.break_index {
                    Some(idx) => {
                        format!("isoSPI: BREAK @ Link {idx} ({})", break_location_label(idx))
                    }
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

        let (pec_color, pec_text) = if !stale && status.bms_state.is_some() {
            if status.any_live_pec_err() {
                (
                    theme.error_color(),
                    format!("PEC: ERR ({} in window)", status.window_pec_error_frames),
                )
            } else if status.window_pec_error_frames > 0 {
                (
                    theme.warning_color(),
                    format!("PEC: OK ({} in window)", status.window_pec_error_frames),
                )
            } else {
                (theme.success_color(), "PEC: OK".to_string())
            }
        } else if status.window_pec_error_frames > 0 {
            (
                theme.warning_color(),
                format!("PEC: — ({} in window)", status.window_pec_error_frames),
            )
        } else {
            (muted, "PEC: —".to_string())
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
    let dir_hint = if break_index == 0 {
        "CW ↓"
    } else if break_index < NUM_CHIPS {
        "↑ CCW | CW ↓"
    } else {
        "↑ CCW"
    };
    let label = format!(
        "isoSPI BREAK @ Link {break_index} ({}) — {dir_hint}",
        break_location_label(break_index)
    );

    let width = ui.available_width().max(1.0);
    let height = 20.0;
    let (rect, resp) = ui.allocate_exact_size(
        eframe::egui::vec2(width, height),
        eframe::egui::Sense::hover(),
    );

    let painter = ui.painter();
    let font_id = eframe::egui::FontId::proportional(10.0);
    let galley = painter.layout_no_wrap(label, font_id, color);

    let pad_x = 8.0;
    let pad_y = 2.0;
    let badge_w = galley.size().x + pad_x * 2.0;
    let badge_h = (galley.size().y + pad_y * 2.0).min(height);
    let badge_rect =
        eframe::egui::Rect::from_center_size(rect.center(), eframe::egui::vec2(badge_w, badge_h));

    let line_stroke = eframe::egui::Stroke::new(1.0_f32, color.linear_multiply(0.65));
    let y = rect.center().y;
    let gap = 6.0;
    if badge_rect.left() - gap > rect.left() {
        painter.line_segment(
            [
                eframe::egui::pos2(rect.left(), y),
                eframe::egui::pos2(badge_rect.left() - gap, y),
            ],
            line_stroke,
        );
    }
    if badge_rect.right() + gap < rect.right() {
        painter.line_segment(
            [
                eframe::egui::pos2(badge_rect.right() + gap, y),
                eframe::egui::pos2(rect.right(), y),
            ],
            line_stroke,
        );
    }

    let bg = eframe::egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 32);
    painter.rect_filled(badge_rect, 4.0, bg);
    painter.rect_stroke(
        badge_rect,
        4.0,
        eframe::egui::Stroke::new(1.0_f32, color.linear_multiply(0.65)),
        eframe::egui::StrokeKind::Inside,
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_bms_status_message() -> daqcore::superdbc::message::Message {
        let json = r#"{
            "content_hash": "0000000000000000000000000000000000000000000000000000000000000000",
            "versions": { "schema_version": "1.1", "hash": "test000" },
            "buses": {
                "SCAN": {
                    "bus_id": 3,
                    "baud_rate": 500000,
                    "nodes": [{ "name": "A_BOX", "is_external": false }],
                    "messages": [{
                        "id": 62,
                        "is_extended_id": false,
                        "message_name": "bms_status",
                        "transmitter": "A_BOX",
                        "receivers": [],
                        "length_bytes": 4,
                        "nominal_period_ms": 200,
                        "priority": 1,
                        "description": "BMS status",
                        "signals": [
                            { "signal_name": "bms_state", "description": "", "data_type": "adbms_state_t", "raw_type": "unsigned", "start_bit": 0, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": { "min": 0.0, "max": 3.0 }, "unit": "", "choices": { "0": "CONNECTING", "1": "READ_LOOP", "2": "RECOVERING", "3": "FATAL" }, "display_format": null },
                            { "signal_name": "is_isospi_break_detected", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 8, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "isospi_break_index", "description": "", "data_type": "uint8_t", "raw_type": "unsigned", "start_bit": 9, "bit_length": 8, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": { "min": 0.0, "max": 15.0 }, "unit": "", "choices": null, "display_format": "integer" },
                            { "signal_name": "RDCV_0_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 17, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDCV_1_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 18, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDCV_2_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 19, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDCV_3_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 20, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDCV_4_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 21, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDCV_5_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 22, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDAUX_0_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 23, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDAUX_1_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 24, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDAUX_2_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 25, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null },
                            { "signal_name": "RDAUX_3_PEC", "description": "", "data_type": "bool", "raw_type": "unsigned", "start_bit": 26, "bit_length": 1, "byte_order": "little_endian", "scale": 1.0, "offset": 0.0, "limits": null, "unit": "", "choices": { "0": "OFF", "1": "ON" }, "display_format": null }
                        ]
                    }]
                }
            }
        }"#;
        let db = daqcore::superdbc::database::Database::from_json(json).unwrap();
        db.buses()[0].messages()[0].clone()
    }

    fn make_frame(
        msg: &daqcore::superdbc::message::Message,
        t: daqcore::time::Time,
        pec_mask: u16,
        break_detected: bool,
        break_index: u8,
        bms_state: u8,
    ) -> daqcore::frame::ParsedFrame {
        let packed: u32 = u32::from(bms_state)
            | (u32::from(break_detected) << 8)
            | (u32::from(break_index) << 9)
            | (u32::from(pec_mask & 0x3FF) << 17);
        let raw_bytes = packed.to_le_bytes().to_vec();
        let decoded = Some(msg.decode(&raw_bytes).unwrap());
        daqcore::frame::ParsedFrame {
            timestamp: t,
            bus_id: 3,
            kind: daqcore::frame::FrameKind::Data,
            dlc: 4,
            identity: 62,
            raw_bytes,
            decoded,
        }
    }

    #[test]
    fn break_locations_map_to_modules_and_chips() {
        assert_eq!(break_location_label(0), "ABOX ↔ Mod 0");
        assert_eq!(break_location_label(1), "Mod 0 Chip 0 ↔ Chip 1");
        assert_eq!(break_location_label(2), "Mod 0 ↔ Mod 1");
        assert_eq!(break_location_label(5), "Mod 2 Chip 0 ↔ Chip 1");
        assert_eq!(break_location_label(8), "Mod 3 ↔ Mod 4");
        assert_eq!(break_location_label(9), "Mod 4 Chip 0 ↔ Chip 1");
        assert_eq!(break_location_label(10), "Mod 4 ↔ ABOX");
    }

    #[test]
    fn bms_status_summary_tracks_latest_state_break_and_window_pecs() {
        let msg = test_bms_status_message();
        let t0 = daqcore::time::Time::now();
        let t1 = t0.offset(200);

        // Older frame: RDCV_1_PEC (bit 1) + RDAUX_2_PEC (bit 8) set, no break, RECOVERING (2)
        let f0 = make_frame(&msg, t0, (1 << 1) | (1 << 8), false, 15, 2);
        // Newer frame: clean PECs, break at Link 3, READ_LOOP (1)
        let f1 = make_frame(&msg, t1, 0, true, 3, 1);

        let (summary, last_update) = bms_status_summary(&[f0, f1]);
        assert_eq!(last_update, Some(t1));
        assert_eq!(summary.bms_state, Some(BmsState::ReadLoop));
        assert_eq!(summary.break_detected, Some(true));
        assert_eq!(summary.break_index, Some(3));
        assert_eq!(summary.active_break(false), Some(3));
        assert_eq!(summary.active_break(true), None);

        assert!(!summary.any_live_pec_err());
        assert_eq!(summary.window_pec_error_frames, 1);
        assert_eq!(summary.window_rdcv_pec_counts[1], 1);
        assert_eq!(summary.window_rdaux_pec_counts[2], 1);
    }
}
