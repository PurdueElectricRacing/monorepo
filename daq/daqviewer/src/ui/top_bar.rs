use crate::{action, model, ui};
use chrono::Datelike as _;
use std::collections::{BTreeMap, HashMap, HashSet};

const TOP_BAR_HEIGHT: f32 = 32.0;
const CALENDAR_POPUP_WIDTH: f32 = 280.0;
const DAY_LIST_MAX_HEIGHT: f32 = 220.0;
const ZOOM_STEP: f32 = 0.1;
const WEEKDAY_LABELS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayOrigin {
    Local,
    Remote,
    Both,
}

impl DayOrigin {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Remote => "Cloud",
            Self::Both => "Local + Cloud",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayClockSummary {
    AllGpsSynced,
    Mixed,
    ManualOnly,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedTrackDay {
    pub day_id: String,
    pub date_iso: String,
    pub title: String,
    pub notes: String,
    pub origin: DayOrigin,
    pub partition_count: usize,
    pub clock_summary: DayClockSummary,
    pub parsed_date: Option<chrono::NaiveDate>,
}

impl MergedTrackDay {
    pub fn display_label(&self) -> String {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarMonth {
    pub year: i32,
    pub month: u32,
}

impl CalendarMonth {
    pub fn from_date(date: chrono::NaiveDate) -> Self {
        Self {
            year: date.year(),
            month: date.month(),
        }
    }

    pub fn prev(self) -> Self {
        if self.month <= 1 {
            Self {
                year: self.year - 1,
                month: 12,
            }
        } else {
            Self {
                year: self.year,
                month: self.month - 1,
            }
        }
    }

    pub fn next(self) -> Self {
        if self.month >= 12 {
            Self {
                year: self.year + 1,
                month: 1,
            }
        } else {
            Self {
                year: self.year,
                month: self.month + 1,
            }
        }
    }

    /// Number of blank cells before day 1 in a Sunday-first calendar grid.
    pub fn leading_blanks(self) -> usize {
        self.date_for_day(1)
            .map(|first| first.weekday().num_days_from_sunday() as usize)
            .unwrap_or(0)
    }

    pub fn days_in_month(self) -> u32 {
        let Some(first) = self.date_for_day(1) else {
            return 0;
        };
        let next = self.next();
        let Some(next_first) = next.date_for_day(1) else {
            return 0;
        };
        (next_first - first).num_days().max(0) as u32
    }

    pub fn date_for_day(self, day: u32) -> Option<chrono::NaiveDate> {
        chrono::NaiveDate::from_ymd_opt(self.year, self.month, day)
    }

    pub fn title(self) -> String {
        let idx = self.month.saturating_sub(1) as usize;
        let name = MONTH_NAMES.get(idx).copied().unwrap_or("Unknown");
        format!("{name} {}", self.year)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockBadge {
    pub label: &'static str,
    pub color: egui::Color32,
    pub tooltip: &'static str,
}

pub fn playhead_clock_badge(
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

pub fn day_clock_badge(summary: DayClockSummary, palette: &ui::theme::Palette) -> ClockBadge {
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
pub fn merge_track_days(
    local: &daqcore::catalog::CatalogSnapshot,
    remote: Option<&daqcore::catalog::CatalogSnapshot>,
) -> Vec<MergedTrackDay> {
    struct DayAccumulator {
        date_iso: String,
        title: String,
        notes: String,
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
                notes: day.notes.clone(),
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
                    notes: day.notes.clone(),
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
                    notes: String::new(),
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
                notes: acc.notes,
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

pub fn show(
    ctx: &egui::Context,
    viewer: &model::ViewerModel,
    pending_actions: &mut Vec<action::Action>,
) {
    let palette = viewer.theme.palette();
    let merged_days = merge_track_days(&viewer.local_catalog, viewer.remote_catalog.as_ref());
    let active_day = viewer
        .active_day
        .as_deref()
        .and_then(|id| merged_days.iter().find(|day| day.day_id == id));

    egui::TopBottomPanel::top("daqviewer_top_bar")
        .exact_height(TOP_BAR_HEIGHT)
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                show_day_navigator(
                    ui,
                    viewer,
                    &merged_days,
                    active_day,
                    palette,
                    pending_actions,
                );

                let playhead_confidence =
                    viewer.clock_confidence_at(viewer.timeline.playhead_utc_ms);
                let badge = playhead_clock_badge(playhead_confidence, palette);
                show_badge(ui, badge);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    show_right_controls(ui, viewer, pending_actions);
                });
            });
        });
}

fn show_day_navigator(
    ui: &mut egui::Ui,
    viewer: &model::ViewerModel,
    merged_days: &[MergedTrackDay],
    active_day: Option<&MergedTrackDay>,
    palette: &ui::theme::Palette,
    pending_actions: &mut Vec<action::Action>,
) {
    let button_text = match active_day {
        Some(day) => format!("{} ▾", day.display_label()),
        None => match viewer.active_day.as_deref() {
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

            show_calendar_grid(ui, viewer, merged_days, active_day, pending_actions);
            ui.separator();
            show_day_list(ui, viewer, merged_days, palette, pending_actions);
        });
}

fn show_calendar_grid(
    ui: &mut egui::Ui,
    viewer: &model::ViewerModel,
    merged_days: &[MergedTrackDay],
    active_day: Option<&MergedTrackDay>,
    pending_actions: &mut Vec<action::Action>,
) {
    let month_state_id = egui::Id::new("daqviewer_calendar_month");
    let default_month = active_day
        .and_then(|day| day.parsed_date)
        .or_else(|| merged_days.iter().find_map(|day| day.parsed_date))
        .map(CalendarMonth::from_date)
        .unwrap_or(CalendarMonth {
            year: 2027,
            month: 1,
        });

    let mut visible_month = ui
        .ctx()
        .data(|data| data.get_temp::<CalendarMonth>(month_state_id))
        .unwrap_or(default_month);

    ui.horizontal(|ui| {
        if ui
            .small_button("◀")
            .on_hover_text("Previous month")
            .clicked()
        {
            visible_month = visible_month.prev();
        }
        ui.with_layout(
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.strong(visible_month.title());
            },
        );
        if ui.small_button("▶").on_hover_text("Next month").clicked() {
            visible_month = visible_month.next();
        }
    });

    ui.ctx()
        .data_mut(|data| data.insert_temp(month_state_id, visible_month));

    let mut days_by_date: HashMap<chrono::NaiveDate, &MergedTrackDay> = HashMap::new();
    for day in merged_days {
        if let Some(date) = day.parsed_date {
            days_by_date.entry(date).or_insert(day);
        }
    }

    let active_date = active_day.and_then(|day| day.parsed_date);
    let leading = visible_month.leading_blanks();
    let total_days = visible_month.days_in_month();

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
                let date = visible_month.date_for_day(day_num);
                let matched = date.and_then(|d| days_by_date.get(&d).copied());
                let is_active = date.is_some() && date == active_date;

                if let Some(track_day) = matched {
                    let is_selected = is_active
                        || viewer.active_day.as_deref() == Some(track_day.day_id.as_str());
                    let label = egui::RichText::new(format!("{day_num:2}")).strong();
                    let response = ui
                        .selectable_label(is_selected, label)
                        .on_hover_text(track_day.display_label());
                    if response.clicked() {
                        pending_actions.push(action::Action::SelectDay(track_day.day_id.clone()));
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

fn show_day_list(
    ui: &mut egui::Ui,
    viewer: &model::ViewerModel,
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
                let selected = viewer.active_day.as_deref() == Some(day.day_id.as_str());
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
    viewer: &model::ViewerModel,
    pending_actions: &mut Vec<action::Action>,
) {
    let (next_theme, theme_label) = match viewer.theme {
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
        pending_actions.push(action::Action::SetZoomFactor(
            viewer.zoom_factor + ZOOM_STEP,
        ));
    }
    let zoom_pct = format!("{:.0}%", viewer.zoom_factor * 100.0);
    if ui
        .small_button(zoom_pct)
        .on_hover_text("Reset UI zoom to 100%")
        .clicked()
    {
        pending_actions.push(action::Action::SetZoomFactor(model::DEFAULT_ZOOM_FACTOR));
    }
    if ui.small_button("-").on_hover_text("Zoom out").clicked() {
        pending_actions.push(action::Action::SetZoomFactor(
            viewer.zoom_factor - ZOOM_STEP,
        ));
    }

    ui.separator();

    if ui
        .add_enabled(viewer.undo.can_redo(), egui::Button::new("Redo").small())
        .on_hover_text("Redo last action")
        .clicked()
    {
        pending_actions.push(action::Action::Redo);
    }
    if ui
        .add_enabled(viewer.undo.can_undo(), egui::Button::new("Undo").small())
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

#[cfg(test)]
mod tests {
    use crate::{action, effect, model, ui};
    use std::num;

    fn make_day(day_id: &str, date_iso: &str, title: &str) -> daqcore::catalog::TrackDay {
        daqcore::catalog::TrackDay {
            day_id: day_id.to_owned(),
            date_iso: date_iso.to_owned(),
            title: title.to_owned(),
            default_asset_id: Some("per27".to_owned()),
            notes: String::new(),
            updated_at_ms: 0,
        }
    }

    fn make_partition(
        day_id: &str,
        partition_id: &str,
        clock_confidence: daqcore::ingest::clock::ClockConfidence,
    ) -> daqcore::catalog::PartitionSummary {
        daqcore::catalog::PartitionSummary {
            day_id: day_id.to_owned(),
            descriptor: daqcore::query::PartitionDescriptor {
                partition_id: partition_id.to_owned(),
                asset_id: "per27".to_owned(),
                superdbc_hash: "abc".to_owned(),
                start_utc_ms: 1_000,
                end_utc_ms: 2_000,
            },
            clock_confidence,
        }
    }

    #[test]
    fn merge_track_days_prefers_local_metadata_and_sorts_newest_first() {
        let local = daqcore::catalog::CatalogSnapshot {
            days: vec![
                make_day("2027-04-10-lot", "2027-04-10", "Local Lot"),
                make_day("2027-04-12-putnam", "2027-04-12", "Local Putnam"),
            ],
            partitions: vec![
                make_partition(
                    "2027-04-12-putnam",
                    "p1",
                    daqcore::ingest::clock::ClockConfidence::GpsSynced,
                ),
                make_partition(
                    "2027-04-10-lot",
                    "p2",
                    daqcore::ingest::clock::ClockConfidence::Manual,
                ),
            ],
            ..Default::default()
        };
        let remote = daqcore::catalog::CatalogSnapshot {
            days: vec![
                make_day("2027-04-12-putnam", "2027-04-12", "Remote Putnam"),
                make_day("2027-04-15-comp", "2027-04-15", "Competition"),
            ],
            partitions: vec![
                make_partition(
                    "2027-04-12-putnam",
                    "p1",
                    daqcore::ingest::clock::ClockConfidence::Manual,
                ),
                make_partition(
                    "2027-04-12-putnam",
                    "p3",
                    daqcore::ingest::clock::ClockConfidence::Manual,
                ),
                make_partition(
                    "2027-04-15-comp",
                    "p4",
                    daqcore::ingest::clock::ClockConfidence::GpsSynced,
                ),
            ],
            ..Default::default()
        };

        let merged = ui::top_bar::merge_track_days(&local, Some(&remote));
        assert_eq!(merged.len(), 3);

        assert_eq!(merged[0].day_id, "2027-04-15-comp");
        assert_eq!(merged[0].origin, ui::top_bar::DayOrigin::Remote);
        assert_eq!(merged[0].partition_count, 1);
        assert_eq!(
            merged[0].clock_summary,
            ui::top_bar::DayClockSummary::AllGpsSynced
        );

        assert_eq!(merged[1].day_id, "2027-04-12-putnam");
        assert_eq!(merged[1].title, "Local Putnam");
        assert_eq!(merged[1].origin, ui::top_bar::DayOrigin::Both);
        assert_eq!(merged[1].partition_count, 2);
        assert_eq!(merged[1].clock_summary, ui::top_bar::DayClockSummary::Mixed);

        assert_eq!(merged[2].day_id, "2027-04-10-lot");
        assert_eq!(merged[2].origin, ui::top_bar::DayOrigin::Local);
        assert_eq!(
            merged[2].clock_summary,
            ui::top_bar::DayClockSummary::ManualOnly
        );
    }

    #[test]
    fn calendar_month_handles_leap_years_and_year_boundaries() {
        let feb_leap = ui::top_bar::CalendarMonth {
            year: 2028,
            month: 2,
        };
        assert_eq!(feb_leap.days_in_month(), 29);

        let feb_common = ui::top_bar::CalendarMonth {
            year: 2027,
            month: 2,
        };
        assert_eq!(feb_common.days_in_month(), 28);

        let jan = ui::top_bar::CalendarMonth {
            year: 2027,
            month: 1,
        };
        assert_eq!(
            jan.prev(),
            ui::top_bar::CalendarMonth {
                year: 2026,
                month: 12
            }
        );

        let dec = ui::top_bar::CalendarMonth {
            year: 2027,
            month: 12,
        };
        assert_eq!(
            dec.next(),
            ui::top_bar::CalendarMonth {
                year: 2028,
                month: 1
            }
        );
        // 2027-04-01 is a Thursday (Sunday=0 => 4 leading blanks).
        let apr = ui::top_bar::CalendarMonth {
            year: 2027,
            month: 4,
        };
        assert_eq!(apr.leading_blanks(), 4);
        assert_eq!(apr.title(), "April 2027");
    }

    #[test]
    fn merge_track_days_synthesizes_entry_for_orphan_partitions() {
        let local = daqcore::catalog::CatalogSnapshot {
            partitions: vec![make_partition(
                "2027-05-01-skidpad",
                "p1",
                daqcore::ingest::clock::ClockConfidence::GpsSynced,
            )],
            ..Default::default()
        };

        let merged = ui::top_bar::merge_track_days(&local, None);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].day_id, "2027-05-01-skidpad");
        assert_eq!(
            merged[0].parsed_date,
            chrono::NaiveDate::from_ymd_opt(2027, 5, 1)
        );
        assert_eq!(merged[0].partition_count, 1);
    }

    #[test]
    fn playhead_clock_badge_maps_all_provenance_states() {
        let palette = ui::theme::Theme::Light.palette();
        assert_eq!(
            ui::top_bar::playhead_clock_badge(
                Some(daqcore::ingest::clock::ClockConfidence::GpsSynced),
                palette,
            )
            .label,
            "GPS Synced"
        );
        assert_eq!(
            ui::top_bar::playhead_clock_badge(
                Some(daqcore::ingest::clock::ClockConfidence::Manual),
                palette,
            )
            .label,
            "Manual Clock"
        );
        assert_eq!(
            ui::top_bar::playhead_clock_badge(None, palette).label,
            "Unlogged"
        );
    }

    #[test]
    fn top_bar_maintains_constant_height_across_day_states() {
        let ctx = egui::Context::default();
        let mut viewer = model::ViewerModel::new(
            num::NonZeroUsize::new(16).unwrap(),
            num::NonZeroUsize::new(16).unwrap(),
        );
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 600.0),
            )),
            ..Default::default()
        };

        let measure_central_top = |viewer: &model::ViewerModel| -> f32 {
            let mut central_top = 0.0_f32;
            let _ = ctx.run(raw_input.clone(), |ctx| {
                let mut actions = Vec::new();
                ui::top_bar::show(ctx, viewer, &mut actions);
                egui::CentralPanel::default().show(ctx, |ui| {
                    central_top = ui.max_rect().top();
                });
            });
            central_top
        };

        let empty_top = measure_central_top(&viewer);

        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Local,
            snapshot: daqcore::catalog::CatalogSnapshot {
                days: vec![make_day("2027-04-12-putnam", "2027-04-12", "Putnam Park")],
                partitions: vec![make_partition(
                    "2027-04-12-putnam",
                    "p1",
                    daqcore::ingest::clock::ClockConfidence::GpsSynced,
                )],
                ..Default::default()
            },
        });
        let mut effects = Vec::new();
        viewer.apply(
            action::Action::SelectDay("2027-04-12-putnam".to_owned()),
            &mut effects,
        );

        let active_top = measure_central_top(&viewer);
        assert!((empty_top - active_top).abs() < 0.01);
    }
}
