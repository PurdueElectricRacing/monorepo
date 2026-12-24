use crate::{action, host};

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

pub(crate) struct ViewerTileBehavior<'a> {
    pub(crate) custom_host: &'a mut dyn host::CustomPaneHost,
    pub(crate) pending_actions: &'a mut Vec<action::Action>,
}

impl egui_tiles::Behavior<Pane> for ViewerTileBehavior<'_> {
    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut Pane,
    ) -> egui_tiles::UiResponse {
        match pane {
            Pane::YtPlot { traces } => {
                ui.label(format!("Y-T Plot ({} traces)", traces.len()));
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
        self.pending_actions
            .push(action::Action::RemovePane(tile_id));
        // Defer removal to ViewerModel::apply so closing a tab records an undo checkpoint.
        false
    }
}
