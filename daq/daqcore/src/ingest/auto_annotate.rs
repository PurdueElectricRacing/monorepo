pub const SPEED_THRESHOLD_MPS: f64 = 1.0;
pub const MIN_STINT_DURATION_MS: i64 = 5_000;
pub const STOP_DEBOUNCE_MS: i64 = 10_000;
pub const CATEGORY_DRIVING_STINT: &str = "driving_stint";
pub const CATEGORY_FAULT: &str = "fault";

/// Approximate motor-shaft RPM per m/s used when only motor or wheel RPM is available.
const MOTOR_RPM_PER_MPS: f64 = 550.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationSource {
    Auto,
    Manual,
}

impl AnnotationSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FaultSeverity {
    Warning,
    Error,
    Fatal,
}

impl FaultSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Fatal => "fatal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "warning" | "warn" => Some(Self::Warning),
            "error" => Some(Self::Error),
            "fatal" => Some(Self::Fatal),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Warning => "WARN",
            Self::Error => "ERROR",
            Self::Fatal => "FATAL",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Warning => "Warning",
            Self::Error => "Error",
            Self::Fatal => "Fatal",
        }
    }

    /// Infer severity from known firmware fault naming when no explicit severity is supplied.
    pub fn resolve_for_signal(signal_id: &str, explicit: Option<Self>) -> Option<Self> {
        if let Some(severity) = explicit {
            return Some(severity);
        }

        let (msg_name, sig_name) = signal_id.split_once('.').unwrap_or(("", signal_id));
        let sig_upper = sig_name.to_ascii_uppercase();
        if sig_upper.starts_with("SDC") && !sig_upper.ends_with("_SWITCH_FAULT") {
            return Some(Self::Fatal);
        }

        match sig_name {
            "PACK_WARM"
            | "PACK_FULL"
            | "PACK_EMPTY"
            | "APPS_BRAKE"
            | "v_noncrit"
            | "front_driveline_rail"
            | "rear_driveline_rail"
            | "bullet_rail"
            | "lv_critical_low"
            | "lv_getting_low"
            | "lv_batt_fifty"
            | "GPS_INVALID_FIX"
            | "GPS_WEAK_FIX"
            | "GPS_INVALID_UTC"
            | "No_GPS_Fix"
            | "Yes_GPS_Fix" => return Some(Self::Warning),
            "PACK_OVERTEMP"
            | "PACK_COLD"
            | "IMD"
            | "BMS_DISCONNECTED"
            | "CELL_UNDERVOLTAGE"
            | "CELL_OVERVOLTAGE"
            | "APPS_wiring_t1"
            | "APPS_wiring_t2"
            | "APPS_IMPLAUSIBLE"
            | "BSE"
            | "bspd"
            | "PRECHARGE_INCOMPLETE"
            | "dash_rail"
            | "abox_rail"
            | "main_rail"
            | "v_crit" => return Some(Self::Error),
            _ if sig_upper.ends_with("_SWITCH_FAULT") => return Some(Self::Error),
            _ => {}
        }

        if !msg_name.is_empty() && is_fault_flag_signal(msg_name, sig_name) {
            return Some(Self::Error);
        }

        None
    }
}

/// Point (`end_utc_ms == None`) or interval annotation aligned with the `annotations` table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Annotation {
    pub annotation_id: String,
    pub day_id: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: Option<i64>,
    pub source: AnnotationSource,
    pub category: String,
    pub severity: Option<FaultSeverity>,
    pub label: String,
    pub notes: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

impl Annotation {
    pub fn fault_signal_id(&self) -> Option<&str> {
        if self.category != CATEGORY_FAULT {
            return None;
        }
        Some(
            self.label
                .strip_prefix("Fault: ")
                .unwrap_or(self.label.as_str())
                .trim(),
        )
    }
}

/// Match fault or error flag channels while excluding multiplexed event/sync wrapper fields.
pub fn is_fault_flag_signal(msg_name: &str, sig_name: &str) -> bool {
    let msg_lower = msg_name.to_ascii_lowercase();
    let sig_lower = sig_name.to_ascii_lowercase();

    // `*_fault_event` and legacy multiplexed `fault_sync_*` carry fault indices instead of flags.
    if msg_lower.ends_with("_fault_event")
        || msg_lower.starts_with("fault_sync_")
        || matches!(sig_lower.as_str(), "idx" | "latched" | "val" | "state")
        || sig_lower.contains("errorreset")
        || sig_lower.contains("error_reset")
    {
        return false;
    }

    if msg_lower.ends_with("_fault_sync")
        || msg_lower.contains("fault")
        || msg_lower.contains("_err")
    {
        return true;
    }

    sig_lower.contains("fault")
        || sig_lower.contains("error")
        || sig_lower == "berror"
        || sig_lower.ends_with("_pec")
}
