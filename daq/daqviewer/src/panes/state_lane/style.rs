use crate::ui;

pub fn fault_badge(priority: daqcore::superdbc::message::FaultPriority) -> &'static str {
    match priority {
        daqcore::superdbc::message::FaultPriority::Warning => "WARN",
        daqcore::superdbc::message::FaultPriority::Error => "ERROR",
        daqcore::superdbc::message::FaultPriority::Fatal => "FATAL",
    }
}

pub fn fault_color(
    priority: daqcore::superdbc::message::FaultPriority,
    palette: &ui::theme::Palette,
) -> egui::Color32 {
    match priority {
        daqcore::superdbc::message::FaultPriority::Warning => palette.fault_warn,
        daqcore::superdbc::message::FaultPriority::Error => palette.fault_error,
        daqcore::superdbc::message::FaultPriority::Fatal => palette.fault_critical,
    }
}

pub fn resolve_label(
    interval: &daqcore::series::DiscreteInterval,
    fault_priority: Option<daqcore::superdbc::message::FaultPriority>,
) -> String {
    let has_named_label = !interval.label.is_empty()
        && !interval.label.starts_with("UNKNOWN_")
        && !interval.label.starts_with("RAW_");
    if has_named_label {
        return interval.label.clone();
    }

    if let Some(priority) = fault_priority {
        if interval.raw_int == 0 {
            "OK (0)".to_owned()
        } else {
            format!("{} ({})", fault_badge(priority), interval.raw_int)
        }
    } else {
        interval.raw_int.to_string()
    }
}

pub fn interval_color(
    label: &str,
    raw_int: i64,
    fault_priority: Option<daqcore::superdbc::message::FaultPriority>,
    palette: &ui::theme::Palette,
) -> egui::Color32 {
    if let Some(priority) = fault_priority {
        return if raw_int == 0 {
            palette.success
        } else {
            fault_color(priority, palette)
        };
    }

    let upper = label.to_ascii_uppercase();
    if contains_any(
        &upper,
        &[
            "FAULT",
            "ERROR",
            "TRIP",
            "LATCH",
            "OVERTEMP",
            "UNDERVOLT",
            "OVERVOLT",
        ],
    ) {
        return palette.fault_error;
    }
    if contains_any(&upper, &["READY", "DRIVING", "ACTIVE", "ENABLED", "CLOSED"])
        || has_token(&upper, "ON")
        || has_token(&upper, "OK")
    {
        return palette.success;
    }
    if contains_any(&upper, &["PRECHARGE", "WAIT", "STANDBY"]) || has_token(&upper, "INIT") {
        return palette.fault_warn;
    }
    if raw_int == 0 || upper == "0" || upper.contains("IDLE") || has_token(&upper, "OFF") {
        return palette.muted_text;
    }

    palette.trace_color(raw_int.unsigned_abs() as usize)
}

pub fn active_interval_at(
    intervals: &[daqcore::series::DiscreteInterval],
    utc_ms: i64,
) -> Option<&daqcore::series::DiscreteInterval> {
    intervals
        .iter()
        .rfind(|iv| iv.start_utc_ms <= utc_ms && utc_ms <= iv.end_utc_ms)
}

/// Choose dark or light foreground text for readable contrast against a filled state bar.
pub fn bar_text_color(fill: egui::Color32) -> egui::Color32 {
    let luminance =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if luminance > 165.0 {
        egui::Color32::from_rgb(15, 23, 42)
    } else {
        egui::Color32::WHITE
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

fn has_token(text: &str, token: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == token)
}

#[cfg(test)]
mod tests {
    use crate::{panes, ui};

    fn interval(
        start_utc_ms: i64,
        end_utc_ms: i64,
        raw_int: i64,
        label: &str,
    ) -> daqcore::series::DiscreteInterval {
        daqcore::series::DiscreteInterval {
            start_utc_ms,
            end_utc_ms,
            raw_int,
            label: label.to_owned(),
        }
    }

    #[test]
    fn fault_labels_and_colors_follow_superdbc_priority() {
        let palette = ui::theme::Theme::Light.palette();

        let cleared = interval(0, 1_000, 0, "UNKNOWN_0");
        assert_eq!(
            panes::state_lane::style::resolve_label(
                &cleared,
                Some(daqcore::superdbc::message::FaultPriority::Fatal)
            ),
            "OK (0)"
        );
        assert_eq!(
            panes::state_lane::style::interval_color(
                "OK (0)",
                0,
                Some(daqcore::superdbc::message::FaultPriority::Fatal),
                palette
            ),
            palette.success
        );

        let active = interval(1_000, 2_000, 1, "UNKNOWN_1");
        for (priority, expected_label, expected_color) in [
            (
                daqcore::superdbc::message::FaultPriority::Warning,
                "WARN (1)",
                palette.fault_warn,
            ),
            (
                daqcore::superdbc::message::FaultPriority::Error,
                "ERROR (1)",
                palette.fault_error,
            ),
            (
                daqcore::superdbc::message::FaultPriority::Fatal,
                "FATAL (1)",
                palette.fault_critical,
            ),
        ] {
            let resolved = panes::state_lane::style::resolve_label(&active, Some(priority));
            assert_eq!(resolved, expected_label);
            assert_eq!(
                panes::state_lane::style::interval_color(&resolved, 1, Some(priority), palette),
                expected_color
            );
        }
    }

    #[test]
    fn named_enum_labels_preserve_text_and_map_semantic_colors() {
        let palette = ui::theme::Theme::Dark.palette();

        let driving = interval(0, 5_000, 2, "DRIVING");
        assert_eq!(
            panes::state_lane::style::resolve_label(&driving, None),
            "DRIVING"
        );
        assert_eq!(
            panes::state_lane::style::interval_color("DRIVING", 2, None, palette),
            palette.success
        );

        assert_eq!(
            panes::state_lane::style::interval_color("PRECHARGE", 1, None, palette),
            palette.fault_warn
        );
        assert_eq!(
            panes::state_lane::style::interval_color("IDLE", 0, None, palette),
            palette.muted_text
        );
        assert_eq!(
            panes::state_lane::style::interval_color("IMD_TRIP", 3, None, palette),
            palette.fault_error
        );
        assert_eq!(
            panes::state_lane::style::interval_color("CUSTOM_MODE", 3, None, palette),
            palette.trace_color(3)
        );
    }

    #[test]
    fn active_interval_at_matches_containing_interval_only() {
        let intervals = vec![
            interval(1_000, 2_000, 0, "IDLE"),
            interval(5_000, 6_000, 1, "DRIVING"),
        ];

        assert_eq!(
            panes::state_lane::style::active_interval_at(&intervals, 1_500).map(|iv| iv.raw_int),
            Some(0)
        );
        assert_eq!(
            panes::state_lane::style::active_interval_at(&intervals, 3_000),
            None
        );
        assert_eq!(
            panes::state_lane::style::active_interval_at(&intervals, 5_000).map(|iv| iv.raw_int),
            Some(1)
        );
    }
}
