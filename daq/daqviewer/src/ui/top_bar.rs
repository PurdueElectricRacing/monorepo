use crate::{action, model, pane, ui};
use chrono::Datelike as _;
use std::collections::{BTreeMap, HashMap, HashSet};

const TOP_BAR_HEIGHT: f32 = 32.0;
const CALENDAR_POPUP_WIDTH: f32 = 280.0;
const CALENDAR_HEADER_HEIGHT: f32 = 22.0;
const DAY_LIST_MAX_HEIGHT: f32 = 220.0;
const BADGE_FILL_ALPHA: f32 = 0.10;
const BADGE_STROKE_ALPHA: f32 = 0.55;
const ICON_BUTTON_SIZE: egui::Vec2 = egui::vec2(20.0, 18.0);
const ZOOM_STEP: f32 = 0.1;
const WEEKDAY_LABELS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const DEFAULT_YEAR: i32 = 2027;

#[derive(Clone, Copy)]
pub struct TopBarInput<'a> {
    pub active_day: Option<&'a str>,
    pub local_catalog: &'a daqcore::catalog::CatalogSnapshot,
    pub remote_catalog: Option<&'a daqcore::catalog::CatalogSnapshot>,
    pub playhead_confidence: Option<daqcore::ingest::clock::ClockConfidence>,
    pub custom_panes: &'a [&'a str],
    pub load_error_count: usize,
    pub theme: ui::theme::Theme,
    pub zoom_factor: f32,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Ephemeral calendar navigation state kept out of UndoSnapshot.
#[derive(Debug, Default)]
pub struct TopBar {
    visible_month: Option<chrono::NaiveDate>,
    synced_day: Option<String>,
    date_filter: Option<chrono::NaiveDate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DayOrigin {
    Local,
    Remote,
    Both,
}

impl DayOrigin {
    const fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Remote => "Cloud",
            Self::Both => "Local + Cloud",
        }
    }

    const fn from_local_flag(is_local: bool) -> Self {
        if is_local { Self::Local } else { Self::Remote }
    }

    const fn merged_with(self, is_local: bool) -> Self {
        match (self, is_local) {
            (Self::Local, true) => Self::Local,
            (Self::Remote, false) => Self::Remote,
            _ => Self::Both,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MergedTrackDay {
    day_id: String,
    date_iso: String,
    title: String,
    origin: DayOrigin,
    gps_count: usize,
    manual_count: usize,
    parsed_date: Option<chrono::NaiveDate>,
}

impl MergedTrackDay {
    fn new(day_id: String, date_iso: String, title: String, is_local: bool) -> Self {
        let parsed_date = parse_iso_date(&date_iso).or_else(|| parse_iso_date(&day_id));
        Self {
            day_id,
            date_iso,
            title,
            origin: DayOrigin::from_local_flag(is_local),
            gps_count: 0,
            manual_count: 0,
            parsed_date,
        }
    }

    fn display_label(&self) -> String {
        format_day_label(&self.day_id, &self.date_iso, &self.title)
    }

    fn clock_badge(
        &self,
        palette: &ui::theme::Palette,
    ) -> (&'static str, egui::Color32, &'static str) {
        match (self.gps_count, self.manual_count) {
            (0, 0) => (
                "No Runs",
                palette.muted_text,
                "No partitions recorded for this track day",
            ),
            (_, 0) => (
                "GPS",
                palette.success,
                "All partitions in this track day are GPS synced",
            ),
            (0, _) => (
                "Manual",
                palette.fault_warn,
                "All partitions in this track day use manual clock anchors",
            ),
            (_, _) => (
                "GPS + Manual",
                palette.fault_info,
                "Contains both GPS-synced and manually anchored partitions",
            ),
        }
    }
}

fn format_day_label(day_id: &str, date_iso: &str, title: &str) -> String {
    let base = if date_iso.is_empty() {
        day_id
    } else {
        date_iso
    };
    if title.is_empty() || title == base {
        base.to_owned()
    } else {
        format!("{base} ({title})")
    }
}

fn active_day_button_label(input: TopBarInput<'_>) -> String {
    let Some(day_id) = input.active_day else {
        return "Select Track Day".to_owned();
    };
    let day = input
        .local_catalog
        .days
        .iter()
        .find(|day| day.day_id == day_id)
        .or_else(|| {
            input
                .remote_catalog
                .and_then(|remote| remote.days.iter().find(|day| day.day_id == day_id))
        });
    match day {
        Some(day) => format_day_label(&day.day_id, &day.date_iso, &day.title),
        None => day_id.to_owned(),
    }
}

fn month_start(date: chrono::NaiveDate) -> chrono::NaiveDate {
    date.with_day(1).unwrap_or(date)
}

fn days_in_month(first_of_month: chrono::NaiveDate) -> u32 {
    first_of_month
        .checked_add_months(chrono::Months::new(1))
        .map(|next| (next - first_of_month).num_days().max(0) as u32)
        .unwrap_or(31)
}

fn playhead_clock_badge(
    confidence: Option<daqcore::ingest::clock::ClockConfidence>,
    palette: &ui::theme::Palette,
) -> (&'static str, egui::Color32, &'static str) {
    match confidence {
        Some(daqcore::ingest::clock::ClockConfidence::GpsSynced) => (
            "GPS Synced",
            palette.success,
            "Canonical SD partition aligned to GPS time frames",
        ),
        Some(daqcore::ingest::clock::ClockConfidence::Manual) => (
            "Manual Clock",
            palette.fault_warn,
            "Canonical SD partition anchored from a manual start timestamp",
        ),
        None => (
            "Unlogged",
            palette.muted_text,
            "Playhead is over an unlogged gap",
        ),
    }
}

/// Merge local and remote track days with local metadata taking precedence, sorted newest-first.
fn merge_track_days(
    local: &daqcore::catalog::CatalogSnapshot,
    remote: Option<&daqcore::catalog::CatalogSnapshot>,
) -> Vec<MergedTrackDay> {
    let mut days: BTreeMap<String, MergedTrackDay> = BTreeMap::new();
    let mut seen_partitions: HashSet<(&str, &str)> = HashSet::new();

    // Process all TrackDay metadata before partitions so real titles/dates from either
    // catalog always win over partition-only placeholders, with local taking precedence.
    let catalogs = [Some((local, true)), remote.map(|catalog| (catalog, false))];

    for (catalog, is_local) in catalogs.into_iter().flatten() {
        for day in &catalog.days {
            days.entry(day.day_id.clone())
                .and_modify(|entry| entry.origin = entry.origin.merged_with(is_local))
                .or_insert_with(|| {
                    MergedTrackDay::new(
                        day.day_id.clone(),
                        day.date_iso.clone(),
                        day.title.clone(),
                        is_local,
                    )
                });
        }
    }

    for (catalog, is_local) in catalogs.into_iter().flatten() {
        for part in &catalog.partitions {
            let entry = days.entry(part.day_id.clone()).or_insert_with(|| {
                MergedTrackDay::new(
                    part.day_id.clone(),
                    part.day_id.clone(),
                    String::new(),
                    is_local,
                )
            });
            entry.origin = entry.origin.merged_with(is_local);
            if seen_partitions.insert((&part.day_id, &part.descriptor.partition_id)) {
                match part.clock_confidence {
                    daqcore::ingest::clock::ClockConfidence::GpsSynced => entry.gps_count += 1,
                    daqcore::ingest::clock::ClockConfidence::Manual => entry.manual_count += 1,
                }
            }
        }
    }

    let mut merged: Vec<MergedTrackDay> = days.into_values().collect();
    merged.sort_by(|a, b| {
        b.date_iso
            .cmp(&a.date_iso)
            .then_with(|| b.day_id.cmp(&a.day_id))
    });
    merged
}

fn parse_iso_date(raw: &str) -> Option<chrono::NaiveDate> {
    let prefix = raw.get(..10)?;
    chrono::NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
}

impl TopBar {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        input: TopBarInput<'_>,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let palette = input.theme.palette();

        egui::Panel::top("daqviewer_top_bar")
            .exact_size(TOP_BAR_HEIGHT)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    self.show_day_navigator(ui, input, palette, pending_actions);

                    if input.active_day.is_some() {
                        let (label, color, tooltip) =
                            playhead_clock_badge(input.playhead_confidence, palette);
                        show_badge(ui, label, color, tooltip);
                    }

                    show_add_pane_menu(ui, input.custom_panes, palette, pending_actions);

                    if input.load_error_count > 0 {
                        let label = if input.load_error_count == 1 {
                            "1 error".to_owned()
                        } else {
                            format!("{} errors", input.load_error_count)
                        };
                        if show_badge_button(
                            ui,
                            &label,
                            palette.fault_error,
                            "Show failed requests and retry",
                        ) {
                            pending_actions
                                .push(action::Action::OpenOverlay(ui::overlay::Modal::LoadErrors));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        show_right_controls(ui, input, palette, pending_actions);
                    });
                });
            });
    }

    fn show_day_navigator(
        &mut self,
        ui: &mut egui::Ui,
        input: TopBarInput<'_>,
        palette: &ui::theme::Palette,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let button_text = active_day_button_label(input);
        let toggle_response = ui
            .add(
                egui::Button::new(egui::RichText::new(button_text).small().strong())
                    .right_text("  "),
            )
            .on_hover_text("Browse track days across local storage and cloud catalog");
        paint_dropdown_arrow(ui, toggle_response.rect, palette.axis_text);

        let popup_resp = egui::Popup::from_toggle_button_response(&toggle_response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(CALENDAR_POPUP_WIDTH);
                ui.set_max_width(CALENDAR_POPUP_WIDTH);

                let merged_days = merge_track_days(input.local_catalog, input.remote_catalog);
                self.show_calendar_grid(
                    ui,
                    input.active_day,
                    &merged_days,
                    palette,
                    pending_actions,
                );
                ui.separator();
                self.show_day_list(ui, input.active_day, &merged_days, palette, pending_actions);
            });
        if popup_resp.is_none() {
            self.date_filter = None;
        }
    }

    fn resolve_visible_month(
        &mut self,
        active_day_id: Option<&str>,
        merged_days: &[MergedTrackDay],
    ) -> chrono::NaiveDate {
        let active_date = active_day_id
            .and_then(|id| merged_days.iter().find(|day| day.day_id == id))
            .and_then(|day| day.parsed_date);
        if self.synced_day.as_deref() != active_day_id {
            if let Some(date) = active_date {
                self.synced_day = active_day_id.map(str::to_owned);
                self.visible_month = Some(month_start(date));
            } else if active_day_id.is_none() {
                self.synced_day = None;
            }
        }
        *self.visible_month.get_or_insert_with(|| {
            active_date
                .or_else(|| merged_days.iter().find_map(|day| day.parsed_date))
                .map(month_start)
                .unwrap_or_else(|| {
                    chrono::NaiveDate::from_ymd_opt(DEFAULT_YEAR, 1, 1).unwrap_or_default()
                })
        })
    }

    fn show_calendar_grid(
        &mut self,
        ui: &mut egui::Ui,
        active_day_id: Option<&str>,
        merged_days: &[MergedTrackDay],
        palette: &ui::theme::Palette,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let mut visible_month = self.resolve_visible_month(active_day_id, merged_days);

        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(egui::RichText::new("‹").size(16.0)).frame(false))
                .on_hover_text("Previous month")
                .clicked()
                && let Some(prev) = visible_month.checked_sub_months(chrono::Months::new(1))
            {
                visible_month = prev;
            }
            let title_width = (ui.available_width() - 24.0).max(0.0);
            ui.allocate_ui_with_layout(
                egui::vec2(title_width, CALENDAR_HEADER_HEIGHT),
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.strong(visible_month.format("%B %Y").to_string());
                },
            );
            if ui
                .add(egui::Button::new(egui::RichText::new("›").size(16.0)).frame(false))
                .on_hover_text("Next month")
                .clicked()
                && let Some(next) = visible_month.checked_add_months(chrono::Months::new(1))
            {
                visible_month = next;
            }
        });
        self.visible_month = Some(visible_month);

        let mut days_by_date: HashMap<chrono::NaiveDate, Vec<&MergedTrackDay>> = HashMap::new();
        for day in merged_days {
            if let Some(date) = day.parsed_date {
                days_by_date.entry(date).or_default().push(day);
            }
        }

        let leading = visible_month.weekday().num_days_from_sunday() as usize;
        let total_days = days_in_month(visible_month);

        egui::Grid::new("daqviewer_calendar_grid")
            .num_columns(7)
            .spacing(egui::vec2(4.0, 4.0))
            .show(ui, |ui| {
                for label in WEEKDAY_LABELS {
                    ui.weak(label);
                }
                ui.end_row();

                for _ in 0..leading {
                    ui.label("");
                }

                let mut col = leading;
                for day_num in 1..=total_days {
                    let date = visible_month.with_day(day_num);
                    let matches = date.and_then(|d| days_by_date.get(&d));

                    if let (Some(date), Some(day_list)) = (date, matches) {
                        let is_selected = self.date_filter == Some(date)
                            || day_list
                                .iter()
                                .any(|day| active_day_id == Some(day.day_id.as_str()));
                        let tooltip = day_list
                            .iter()
                            .map(|day| day.display_label())
                            .collect::<Vec<_>>()
                            .join("\n");
                        let label = egui::RichText::new(format!("{day_num:2}")).strong();
                        let response = ui
                            .selectable_label(is_selected, label)
                            .on_hover_text(tooltip);

                        if day_list.len() > 1 {
                            let dot_center =
                                egui::pos2(response.rect.center().x, response.rect.bottom() - 2.0);
                            ui.painter().circle_filled(dot_center, 1.5, palette.accent);
                        }

                        if response.clicked() {
                            if day_list.len() == 1 {
                                self.date_filter = None;
                                pending_actions
                                    .push(action::Action::SelectDay(day_list[0].day_id.clone()));
                                ui.close();
                            } else {
                                self.date_filter = if self.date_filter == Some(date) {
                                    None
                                } else {
                                    Some(date)
                                };
                            }
                        }
                    } else {
                        ui.weak(format!("{day_num:2}"));
                    }

                    col += 1;
                    if col == 7 {
                        col = 0;
                        ui.end_row();
                    }
                }
            });
    }

    fn show_day_list(
        &mut self,
        ui: &mut egui::Ui,
        active_day_id: Option<&str>,
        merged_days: &[MergedTrackDay],
        palette: &ui::theme::Palette,
        pending_actions: &mut Vec<action::Action>,
    ) {
        if merged_days.is_empty() {
            ui.label(egui::RichText::new("No track days loaded").italics().weak());
            return;
        }

        if let Some(filter_date) = self.date_filter {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("Sessions on {}", filter_date.format("%Y-%m-%d")))
                        .small()
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Show all").clicked() {
                        self.date_filter = None;
                    }
                });
            });
        }

        let active_filter = self.date_filter;
        egui::ScrollArea::vertical()
            .id_salt("daqviewer_day_list")
            .max_height(DAY_LIST_MAX_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for day in merged_days
                    .iter()
                    .filter(|day| active_filter.is_none() || day.parsed_date == active_filter)
                {
                    let selected = active_day_id == Some(day.day_id.as_str());
                    let (label, color, tooltip) = day.clock_badge(palette);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected, day.display_label()).clicked() {
                            self.date_filter = None;
                            pending_actions.push(action::Action::SelectDay(day.day_id.clone()));
                            ui.close();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            show_badge(ui, label, color, tooltip);
                            ui.label(egui::RichText::new(day.origin.label()).small().weak());
                        });
                    });
                }
            });
    }
}

fn show_right_controls(
    ui: &mut egui::Ui,
    input: TopBarInput<'_>,
    palette: &ui::theme::Palette,
    pending_actions: &mut Vec<action::Action>,
) {
    let (next_theme, theme_label) = match input.theme {
        ui::theme::Theme::Light => (ui::theme::Theme::Dark, "Dark"),
        ui::theme::Theme::Dark => (ui::theme::Theme::Light, "Light"),
    };
    if ui
        .small_button(theme_label)
        .on_hover_text("Switch color theme")
        .clicked()
    {
        pending_actions.push(action::Action::SetTheme(next_theme));
    }

    ui.separator();

    if ui.small_button("+").on_hover_text("Zoom in").clicked() {
        pending_actions.push(action::Action::SetZoomFactor(input.zoom_factor + ZOOM_STEP));
    }
    let zoom_pct = format!("{:.0}%", input.zoom_factor * 100.0);
    if ui
        .small_button(zoom_pct)
        .on_hover_text("Reset UI zoom to 100%")
        .clicked()
    {
        pending_actions.push(action::Action::SetZoomFactor(model::DEFAULT_ZOOM_FACTOR));
    }
    if ui.small_button("-").on_hover_text("Zoom out").clicked() {
        pending_actions.push(action::Action::SetZoomFactor(input.zoom_factor - ZOOM_STEP));
    }

    ui.separator();

    if history_icon_button(ui, true, input.can_redo, palette, "Redo (Ctrl+Shift+Z)") {
        pending_actions.push(action::Action::Redo);
    }
    if history_icon_button(ui, false, input.can_undo, palette, "Undo (Ctrl+Z)") {
        pending_actions.push(action::Action::Undo);
    }

    ui.separator();

    if ui
        .small_button("Share")
        .on_hover_text("Copy shareable link")
        .clicked()
    {
        pending_actions.push(action::Action::RequestShareLink);
    }
}

fn show_add_pane_menu(
    ui: &mut egui::Ui,
    custom_panes: &[&str],
    palette: &ui::theme::Palette,
    pending_actions: &mut Vec<action::Action>,
) {
    let toggle_response = ui
        .add(egui::Button::new(egui::RichText::new("+ Pane").small()).right_text("  "))
        .on_hover_text("Add a pane");
    paint_dropdown_arrow(ui, toggle_response.rect, palette.axis_text);

    egui::Popup::from_toggle_button_response(&toggle_response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for pane in action::Action::builtin_panes() {
                if ui.button(pane.title()).clicked() {
                    pending_actions.push(action::Action::AddPane(pane));
                    ui.close();
                }
            }
            if !custom_panes.is_empty() {
                ui.separator();
                for &kind in custom_panes {
                    if ui.button(kind).clicked() {
                        pending_actions.push(action::Action::AddPane(pane::Pane::Custom {
                            kind: kind.to_owned(),
                            id: String::new(),
                        }));
                        ui.close();
                    }
                }
            }
        });
}

fn history_icon_button(
    ui: &mut egui::Ui,
    is_redo: bool,
    enabled: bool,
    palette: &ui::theme::Palette,
    tooltip: &str,
) -> bool {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(ICON_BUTTON_SIZE, sense);
    let color = if !enabled {
        palette.muted_text.gamma_multiply(0.35)
    } else if response.hovered() {
        palette.axis_text
    } else {
        palette.muted_text
    };
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, palette.accent.gamma_multiply(0.14));
        ui.painter().rect_stroke(
            rect,
            3.0,
            egui::Stroke::new(1.0_f32, palette.accent.gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        );
    }
    let dir = if is_redo { 1.0_f32 } else { -1.0_f32 };
    let c = rect.center();
    let stroke = egui::Stroke::new(1.4_f32, color);
    let tip = c + egui::vec2(dir * 5.0, -2.5);
    let points = vec![
        tip,
        c + egui::vec2(-dir * 1.5, -2.5),
        c + egui::vec2(-dir * 4.5, -0.5),
        c + egui::vec2(-dir * 4.5, 2.5),
        c + egui::vec2(-dir * 1.5, 4.0),
        c + egui::vec2(dir * 2.5, 4.0),
    ];
    ui.painter().add(egui::Shape::line(points, stroke));
    ui.painter()
        .line_segment([tip, tip + egui::vec2(-dir * 2.8, -2.5)], stroke);
    ui.painter()
        .line_segment([tip, tip + egui::vec2(-dir * 2.8, 2.5)], stroke);

    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_text(tooltip).clicked()
}

fn paint_dropdown_arrow(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    let center = egui::pos2(rect.right() - 9.0, rect.center().y + 0.5);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            center + egui::vec2(-3.5, -2.0),
            center + egui::vec2(3.5, -2.0),
            center + egui::vec2(0.0, 2.5),
        ],
        color,
        egui::Stroke::NONE,
    ));
}

fn badge_button(label: &str, color: egui::Color32, sense: egui::Sense) -> egui::Button<'_> {
    let fill = color.gamma_multiply(BADGE_FILL_ALPHA);
    let stroke = color.gamma_multiply(BADGE_STROKE_ALPHA);
    egui::Button::new(egui::RichText::new(label).small().strong().color(color))
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .corner_radius(3.0)
        .sense(sense)
}

fn show_badge(ui: &mut egui::Ui, label: &str, color: egui::Color32, tooltip: &str) {
    ui.add(badge_button(label, color, egui::Sense::hover()))
        .on_hover_text(tooltip);
}

fn show_badge_button(ui: &mut egui::Ui, label: &str, color: egui::Color32, tooltip: &str) -> bool {
    ui.add(badge_button(label, color, egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}
