use crate::{action, effect, host, model, panes, ui};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    YtPlot {
        traces: Vec<action::ChannelSpec>,
    },
    XyScatter {
        x: Option<action::ChannelSpec>,
        y: Option<action::ChannelSpec>,
        color: Option<action::ChannelSpec>,
    },
    GpsMap {
        color: Option<action::ChannelSpec>,
    },
    StateLane {
        channels: Vec<action::ChannelSpec>,
    },
    Custom {
        kind: String,
        id: String,
    },
}

pub struct PaneContext<'a> {
    pub timeline: &'a model::TimelineViewport,
    pub theme: ui::theme::Theme,
    pub partitions: &'a [daqcore::query::PartitionDescriptor],
    pub signals: &'a [ui::signal_picker::SignalCandidate],
    pub query_engine: &'a mut daqcore::query::engine::QueryEngine,
    pub in_flight_tiles: &'a mut HashSet<daqcore::query::tile::TileKey>,
    pub failed_tiles: &'a HashMap<daqcore::query::tile::TileKey, String>,
    pub yt_plot_states: &'a mut HashMap<egui_tiles::TileId, panes::yt_plot::YtPlotState>,
    pub effects: &'a mut Vec<effect::Effect>,
    pub pending_actions: &'a mut Vec<action::Action>,
}

impl PaneContext<'_> {
    pub fn query_signal(
        &mut self,
        signal: &daqcore::query::SignalRef,
        lod: daqcore::query::LodSelection,
    ) -> daqcore::query::QueryResult {
        let request = daqcore::query::QueryRequest {
            signal,
            start_utc_ms: self.timeline.start_utc_ms,
            end_utc_ms: self.timeline.end_utc_ms,
            lod,
        };
        let result = self.query_engine.query(self.partitions, &request);
        model::enqueue_missing_tiles(
            &result.missing_tiles,
            self.failed_tiles,
            self.in_flight_tiles,
            self.effects,
        );
        result
    }
}

pub struct ViewerTileBehavior<'a> {
    pub custom_host: &'a mut dyn host::CustomPaneHost,
    pub ctx: PaneContext<'a>,
}

impl egui_tiles::Behavior<Pane> for ViewerTileBehavior<'_> {
    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        tile_id: egui_tiles::TileId,
        pane: &mut Pane,
    ) -> egui_tiles::UiResponse {
        match pane {
            Pane::YtPlot { traces } => {
                panes::yt_plot::show(ui, tile_id, traces, &mut self.ctx);
            }
            Pane::XyScatter { .. } => {
                ui.label("X-Y Scatter");
            }
            Pane::GpsMap { .. } => {
                ui.label("GPS Map");
            }
            Pane::StateLane { channels } => {
                ui.label(format!("State Lane ({} channels)", channels.len()));
            }
            Pane::Custom { kind, id } => {
                self.custom_host.show_custom_pane(ui, kind, id);
            }
        }
        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        match pane {
            Pane::YtPlot { .. } => "Y-T Plot".into(),
            Pane::XyScatter { .. } => "X-Y Scatter".into(),
            Pane::GpsMap { .. } => "GPS Map".into(),
            Pane::StateLane { .. } => "State Lane".into(),
            Pane::Custom { kind, .. } => kind.as_str().into(),
        }
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: true,
            ..Default::default()
        }
    }

    fn is_tab_closable(
        &self,
        tiles: &egui_tiles::Tiles<Pane>,
        tile_id: egui_tiles::TileId,
    ) -> bool {
        matches!(tiles.get(tile_id), Some(egui_tiles::Tile::Pane(_)))
    }

    fn on_tab_close(
        &mut self,
        _tiles: &mut egui_tiles::Tiles<Pane>,
        tile_id: egui_tiles::TileId,
    ) -> bool {
        self.ctx
            .pending_actions
            .push(action::Action::RemovePane(tile_id));
        // Defer removal to ViewerModel::apply so closing a tab records an undo checkpoint.
        false
    }
}
