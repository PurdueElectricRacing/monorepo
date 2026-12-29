use crate::{action, model, ui};
use chrono::Datelike as _;
use std::collections::{BTreeMap, HashMap, HashSet};

const TOP_BAR_HEIGHT: f32 = 32.0;
const CALENDAR_POPUP_WIDTH: f32 = 280.0;
const DAY_LIST_MAX_HEIGHT: f32 = 220.0;
const ZOOM_STEP: f32 = 0.1;
const WEEKDAY_LABELS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const DEFAULT_YEAR: i32 = 2027;

#[derive(Clone, Copy)]
pub struct TopBarInput<'a> {
    pub active_day: Option<&'a str>,
    pub local_catalog: &'a daqcore::catalog::CatalogSnapshot,
    pub remote_catalog: Option<&'a daqcore::catalog::CatalogSnapshot>,
    pub playhead_confidence: Option<daqcore::ingest::clock::ClockConfidence>,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DayClockSummary {
    AllGpsSynced,
    Mixed,
    ManualOnly,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MergedTrackDay {
    day_id: String,
    date_iso: String,
    title: String,
    origin: DayOrigin,
    partition_count: usize,
    clock_summary: DayClockSummary,
    parsed_date: Option<chrono::NaiveDate>,
}

impl MergedTrackDay {
    fn display_label(&self) -> String {
        let base = if self.date_iso.is_empty() {
            self.day_id.as_str()
        } else {
            self.date_iso.as_str()
        };
        if self.title.is_empty() || self.title == base {
            base.to_owned()
        } else {
            format!("{base} — {}", self.title)
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClockBadge {
    label: &'static str,
    color: egui::Color32,
    tooltip: &'static str,
}

fn playhead_clock_badge(
    confidence: Option<daqcore::ingest::clock::ClockConfidence>,
    palette: &ui::theme::Palette,
) -> ClockBadge {
    match confidence {
        Some(daqcore::ingest::clock::ClockConfidence::GpsSynced) => ClockBadge {
            label: "GPS Synced",
            color: egui::Color32::from_rgb(22, 163, 74),
            tooltip: "Canonical SD partition aligned to GPS time frames",
        },
        Some(daqcore::ingest::clock::ClockConfidence::Manual) => ClockBadge {
            label: "Manual Clock",
            color: palette.fault_warn,
            tooltip: "Canonical SD partition anchored from a manual start timestamp",
        },
        None => ClockBadge {
            label: "Unlogged",
            color: palette.muted_text,
            tooltip: "Playhead is over an unlogged gap or no track day is active",
        },
    }
}

fn day_clock_badge(summary: DayClockSummary, palette: &ui::theme::Palette) -> ClockBadge {
    match summary {
        DayClockSummary::AllGpsSynced => ClockBadge {
            label: "GPS",
            color: egui::Color32::from_rgb(22, 163, 74),
            tooltip: "All partitions in this track day are GPS synced",
        },
        DayClockSummary::Mixed => ClockBadge {
            label: "GPS + Manual",
            color: palette.fault_info,
            tooltip: "Contains both GPS-synced and manually anchored partitions",
        },
        DayClockSummary::ManualOnly => ClockBadge {
            label: "Manual",
            color: palette.fault_warn,
            tooltip: "All partitions in this track day use manual clock anchors",
        },
        DayClockSummary::Empty => ClockBadge {
            label: "No Runs",
            color: palette.muted_text,
            tooltip: "No partitions recorded for this track day",
        },
    }
}

/// Merge local and remote track days with local metadata taking precedence, sorted newest-first.
fn merge_track_days(
    local: &daqcore::catalog::CatalogSnapshot,
    remote: Option<&daqcore::catalog::CatalogSnapshot>,
) -> Vec<MergedTrackDay> {
    struct DayAccumulator {
        date_iso: String,
        title: String,
        has_local: bool,
        has_remote: bool,
        seen_partitions: HashSet<String>,
        gps_count: usize,
        manual_count: usize,
    }

    let mut days: BTreeMap<String, DayAccumulator> = BTreeMap::new();

    for day in &local.days {
        days.insert(
            day.day_id.clone(),
            DayAccumulator {
                date_iso: day.date_iso.clone(),
                title: day.title.clone(),
                has_local: true,
                has_remote: false,
                seen_partitions: HashSet::new(),
                gps_count: 0,
                manual_count: 0,
            },
        );
    }

    if let Some(remote) = remote {
        for day in &remote.days {
            days.entry(day.day_id.clone())
                .and_modify(|acc| {
                    acc.has_remote = true;
                })
                .or_insert_with(|| DayAccumulator {
                    date_iso: day.date_iso.clone(),
                    title: day.title.clone(),
                    has_local: false,
                    has_remote: true,
                    seen_partitions: HashSet::new(),
                    gps_count: 0,
                    manual_count: 0,
                });
        }
    }

    let mut ingest_partitions = |partitions: &[daqcore::catalog::PartitionSummary],
                                 is_local: bool| {
        for part in partitions {
            let acc = days
                .entry(part.day_id.clone())
                .or_insert_with(|| DayAccumulator {
                    date_iso: part.day_id.clone(),
                    title: String::new(),
                    has_local: is_local,
                    has_remote: !is_local,
                    seen_partitions: HashSet::new(),
                    gps_count: 0,
                    manual_count: 0,
                });
            if is_local {
                acc.has_local = true;
            } else {
                acc.has_remote = true;
            }
            if acc
                .seen_partitions
                .insert(part.descriptor.partition_id.clone())
            {
                match part.clock_confidence {
                    daqcore::ingest::clock::ClockConfidence::GpsSynced => acc.gps_count += 1,
                    daqcore::ingest::clock::ClockConfidence::Manual => acc.manual_count += 1,
                }
            }
        }
    };

    // Process local partitions before remote so local clock provenance wins on duplicate IDs.
    ingest_partitions(&local.partitions, true);
    if let Some(remote) = remote {
        ingest_partitions(&remote.partitions, false);
    }

    let mut merged: Vec<MergedTrackDay> = days
        .into_iter()
        .map(|(day_id, acc)| {
            let origin = match (acc.has_local, acc.has_remote) {
                (true, true) => DayOrigin::Both,
                (true, false) => DayOrigin::Local,
                (false, true) => DayOrigin::Remote,
                (false, false) => DayOrigin::Local,
            };
            let clock_summary = match (acc.gps_count, acc.manual_count) {
                (0, 0) => DayClockSummary::Empty,
                (_, 0) => DayClockSummary::AllGpsSynced,
                (0, _) => DayClockSummary::ManualOnly,
                (_, _) => DayClockSummary::Mixed,
            };
            let parsed_date = parse_iso_date(&acc.date_iso).or_else(|| parse_iso_date(&day_id));
            MergedTrackDay {
                day_id,
                date_iso: acc.date_iso,
                title: acc.title,
                origin,
                partition_count: acc.seen_partitions.len(),
                clock_summary,
                parsed_date,
            }
        })
        .collect();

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
        ctx: &egui::Context,
        input: TopBarInput<'_>,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let palette = input.theme.palette();
        let merged_days = merge_track_days(input.local_catalog, input.remote_catalog);
        let active_day = input
            .active_day
            .and_then(|id| merged_days.iter().find(|day| day.day_id == id));

        egui::TopBottomPanel::top("daqviewer_top_bar")
            .exact_height(TOP_BAR_HEIGHT)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    self.show_day_navigator(
                        ui,
                        input.active_day,
                        &merged_days,
                        active_day,
                        palette,
                        pending_actions,
                    );

                    let badge = playhead_clock_badge(input.playhead_confidence, palette);
                    show_badge(ui, badge);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        show_right_controls(ui, input, pending_actions);
                    });
                });
            });
    }

    fn show_day_navigator(
        &mut self,
        ui: &mut egui::Ui,
        active_day_id: Option<&str>,
        merged_days: &[MergedTrackDay],
        active_day: Option<&MergedTrackDay>,
        palette: &ui::theme::Palette,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let button_text = match active_day {
            Some(day) => format!("{} ▾", day.display_label()),
            None => match active_day_id {
                Some(day_id) => format!("{day_id} ▾"),
                None => "Select Track Day ▾".to_owned(),
            },
        };
        let toggle_response = ui
            .add(egui::Button::new(egui::RichText::new(button_text).strong()))
            .on_hover_text("Browse track days across local storage and cloud catalog");

        egui::Popup::from_toggle_button_response(&toggle_response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(CALENDAR_POPUP_WIDTH);
                ui.set_max_width(CALENDAR_POPUP_WIDTH);

                self.show_calendar_grid(
                    ui,
                    active_day_id,
                    merged_days,
                    active_day,
                    pending_actions,
                );
                ui.separator();
                show_day_list(ui, active_day_id, merged_days, palette, pending_actions);
            });
    }

    fn resolve_visible_month(
        &mut self,
        active_day_id: Option<&str>,
        merged_days: &[MergedTrackDay],
        active_day: Option<&MergedTrackDay>,
    ) -> chrono::NaiveDate {
        if self.synced_day.as_deref() != active_day_id {
            self.synced_day = active_day_id.map(str::to_owned);
            if let Some(date) = active_day.and_then(|day| day.parsed_date) {
                self.visible_month = Some(month_start(date));
            }
        }
        *self.visible_month.get_or_insert_with(|| {
            active_day
                .and_then(|day| day.parsed_date)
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
        active_day: Option<&MergedTrackDay>,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let mut visible_month = self.resolve_visible_month(active_day_id, merged_days, active_day);

        ui.horizontal(|ui| {
            if ui
                .small_button("◀")
                .on_hover_text("Previous month")
                .clicked()
                && let Some(prev) = visible_month.checked_sub_months(chrono::Months::new(1))
            {
                visible_month = prev;
            }
            ui.with_layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.strong(visible_month.format("%B %Y").to_string());
                },
            );
            if ui.small_button("▶").on_hover_text("Next month").clicked()
                && let Some(next) = visible_month.checked_add_months(chrono::Months::new(1))
            {
                visible_month = next;
            }
        });
        self.visible_month = Some(visible_month);

        let mut days_by_date: HashMap<chrono::NaiveDate, &MergedTrackDay> = HashMap::new();
        for day in merged_days {
            if let Some(date) = day.parsed_date {
                days_by_date.entry(date).or_insert(day);
            }
        }

        let active_date = active_day.and_then(|day| day.parsed_date);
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
                    let matched = date.and_then(|d| days_by_date.get(&d).copied());
                    let is_active = date.is_some() && date == active_date;

                    if let Some(track_day) = matched {
                        let is_selected =
                            is_active || active_day_id == Some(track_day.day_id.as_str());
                        let label = egui::RichText::new(format!("{day_num:2}")).strong();
                        let response = ui
                            .selectable_label(is_selected, label)
                            .on_hover_text(track_day.display_label());
                        if response.clicked() {
                            pending_actions
                                .push(action::Action::SelectDay(track_day.day_id.clone()));
                            ui.close();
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
}

fn show_day_list(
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

    egui::ScrollArea::vertical()
        .id_salt("daqviewer_day_list")
        .max_height(DAY_LIST_MAX_HEIGHT)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for day in merged_days {
                let selected = active_day_id == Some(day.day_id.as_str());
                let badge = day_clock_badge(day.clock_summary, palette);
                ui.horizontal(|ui| {
                    if ui.selectable_label(selected, day.display_label()).clicked() {
                        pending_actions.push(action::Action::SelectDay(day.day_id.clone()));
                        ui.close();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        show_badge(ui, badge);
                        let meta = format!("{} · {}r", day.origin.label(), day.partition_count);
                        ui.label(egui::RichText::new(meta).small().weak());
                    });
                });
            }
        });
}

fn show_right_controls(
    ui: &mut egui::Ui,
    input: TopBarInput<'_>,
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

    if ui
        .add_enabled(input.can_redo, egui::Button::new("Redo").small())
        .on_hover_text("Redo last action")
        .clicked()
    {
        pending_actions.push(action::Action::Redo);
    }
    if ui
        .add_enabled(input.can_undo, egui::Button::new("Undo").small())
        .on_hover_text("Undo last action")
        .clicked()
    {
        pending_actions.push(action::Action::Undo);
    }
}

fn show_badge(ui: &mut egui::Ui, badge: ClockBadge) {
    let fill = badge.color.gamma_multiply(0.16);
    egui::Frame::NONE
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, badge.color))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(badge.label)
                    .small()
                    .strong()
                    .color(badge.color),
            )
            .on_hover_text(badge.tooltip);
        });
}
