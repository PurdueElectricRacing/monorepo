pub const CATEGORY_DRIVING_STINT: &str = "driving_stint";
pub const CATEGORY_FAULT: &str = "fault";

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
}

/// Point (`end_utc_ms == None`) or interval annotation shared across ingest, storage, and viewer.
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
