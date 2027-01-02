use crate::{pane, panes, ui};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDownload {
    pub filename: String,
    pub mime: String,
    pub bytes: Vec<u8>,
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
        outlier_radius: panes::gps_plot::OutlierRadius,
        lod_window: panes::gps_plot::LodWindow,
    },
    AddPane(pane::Pane),
    RemovePane(egui_tiles::TileId),
    RetryFailedFetches,
    RequestShareLink,
    DownloadFile(FileDownload),
    OpenOverlay(ui::overlay::Modal),
    CloseOverlay,
    SetTheme(ui::theme::Theme),
    SetZoomFactor(f32),
    Undo,
    Redo,
}

impl Action {
    pub fn spawnable_panes(custom_kinds: &[&str]) -> Vec<pane::Pane> {
        let mut panes = vec![
            pane::Pane::LinePlot { traces: Vec::new() },
            pane::Pane::ScatterPlot(panes::scatter_plot::ScatterPlot::default()),
            pane::Pane::GpsPlot(panes::gps_plot::GpsPlot::default()),
            pane::Pane::StateLane {
                channels: Vec::new(),
            },
        ];
        for kind in custom_kinds {
            panes.push(pane::Pane::Custom {
                kind: (*kind).to_owned(),
                id: String::new(),
            });
        }
        panes
    }
}
