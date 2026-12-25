#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ThemeKind {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelSpec {
    pub signal: daqcore::query::SignalRef,
    pub dashed: bool,
}

impl ChannelSpec {
    pub fn raw(name: impl Into<String>) -> Self {
        Self {
            signal: daqcore::query::SignalRef::Raw(name.into()),
            dashed: false,
        }
    }

    pub fn canonical(id: impl Into<String>) -> Self {
        Self {
            signal: daqcore::query::SignalRef::Canonical(id.into()),
            dashed: false,
        }
    }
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
    SetPlaybackRate(f32),
    AddTrace {
        pane_id: egui_tiles::TileId,
        channel: ChannelSpec,
    },
    RemoveTrace {
        pane_id: egui_tiles::TileId,
        channel_idx: usize,
    },
    RemovePane(egui_tiles::TileId),
    SetTheme(ThemeKind),
    SetZoomFactor(f32),
    Undo,
    Redo,
}
