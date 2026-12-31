use crate::ui;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScatterSlot {
    X,
    Y,
    Color,
}

/// Domain transitions applied through ViewerModel::apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SelectDay(String),
    SetViewport {
        start_utc_ms: i64,
        end_utc_ms: i64,
    },
    /// Update viewport bounds during an active drag without recording a new undo checkpoint.
    PreviewViewport {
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
    SetScatterChannel {
        pane_id: egui_tiles::TileId,
        slot: ScatterSlot,
        channel: Option<ChannelSpec>,
    },
    SetScatterOptions {
        pane_id: egui_tiles::TileId,
        equal_aspect: bool,
        show_g_rings: bool,
    },
    SetGpsColor {
        pane_id: egui_tiles::TileId,
        channel: Option<ChannelSpec>,
    },
    SetGpsOptions {
        pane_id: egui_tiles::TileId,
        max_distance_m: u32,
        full_res_threshold_secs: u32,
        overview_10hz_threshold_secs: u32,
    },
    RemovePane(egui_tiles::TileId),
    OpenOverlay(ui::overlay::Modal),
    CloseOverlay,
    SetTheme(ui::theme::Theme),
    SetZoomFactor(f32),
    Undo,
    Redo,
}
