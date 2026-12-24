#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ThemeKind {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelSpec {
    pub signal: daqcore::query::SignalRef,
    pub label: Option<String>,
    pub dashed: bool,
}

impl ChannelSpec {
    pub fn raw(name: impl Into<String>) -> Self {
        Self {
            signal: daqcore::query::SignalRef::Raw(name.into()),
            label: None,
            dashed: false,
        }
    }

    pub fn canonical(id: impl Into<String>) -> Self {
        Self {
            signal: daqcore::query::SignalRef::Canonical(id.into()),
            label: None,
            dashed: false,
        }
    }
}

/// Lightweight formula definition carried in catalog snapshots until FormulaEngine lands.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DerivedSignalDraft {
    pub formula_id: String,
    pub name: String,
    pub expression: String,
    pub unit: String,
    pub updated_at_ms: i64,
    pub deleted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExportFormat {
    Csv,
    Parquet,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportRequest {
    pub day_id: String,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub channels: Vec<ChannelSpec>,
    pub format: ExportFormat,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PushSelection {
    pub day_ids: Vec<String>,
    pub include_catalog: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlayModal {
    FormulaEditor,
    AssetManager,
    Export,
    AnnotationEditor,
    CloudPush,
    CopyFallback {
        title: String,
        filename: String,
        text: String,
    },
}

/// Domain transitions applied through ViewerModel::apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SelectDay(String),
    SetViewport {
        start_utc_ms: i64,
        end_utc_ms: i64,
    },
    SetPlayhead(i64),
    SetPlaying(bool),
    AddTrace {
        pane_id: egui_tiles::TileId,
        channel: ChannelSpec,
    },
    RemoveTrace {
        pane_id: egui_tiles::TileId,
        channel_idx: usize,
    },
    UpsertAnnotation(daqcore::annotation::Annotation),
    DeleteAnnotation(String),
    UpsertAsset(daqcore::asset::Asset),
    UpsertFormula(DerivedSignalDraft),
    SetTheme(ThemeKind),
    SetZoomFactor(f32),
    OpenOverlay(OverlayModal),
    CloseOverlay,
    SubmitExport(ExportRequest),
    ConfirmCloudPush(PushSelection),
    SaveOffline(String),
    CopyOrDownload {
        title: String,
        filename: String,
        mime: &'static str,
        bytes: Vec<u8>,
    },
    Undo,
    Redo,
}
