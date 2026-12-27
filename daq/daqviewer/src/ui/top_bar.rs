use crate::ui;
use chrono::Datelike as _;
use std::collections::{BTreeMap, HashSet};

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

pub fn day_clock_badge(
    summary: DayClockSummary,
    palette: &ui::theme::Palette,
) -> ClockBadge {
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

    let mut ingest_partitions = |partitions: &[daqcore::catalog::PartitionSummary], is_local: bool| {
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

#[cfg(test)]
mod tests {
    use crate::ui;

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
}
