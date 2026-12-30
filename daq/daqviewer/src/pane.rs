use crate::{action, effect, host, model, panes, ui};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    LinePlot { traces: Vec<action::ChannelSpec> },
    ScatterPlot(panes::scatter_plot::ScatterPlot),
    GpsMap { color: Option<action::ChannelSpec> },
    StateLane { channels: Vec<action::ChannelSpec> },
    Custom { kind: String, id: String },
}

#[derive(Debug)]
pub enum PaneState {
    LinePlot(panes::line_plot::LinePlotState),
    ScatterPlot(panes::scatter_plot::ScatterPlotState),
}

pub struct PaneContext<'a> {
    pub timeline: &'a model::TimelineViewport,
    pub theme: ui::theme::Theme,
    pub partitions: &'a [daqcore::query::PartitionDescriptor],
    pub query_engine: &'a mut daqcore::query::engine::QueryEngine,
    pub in_flight_tiles: &'a mut HashSet<daqcore::query::tile::TileKey>,
    pub failed_tiles: &'a HashMap<daqcore::query::tile::TileKey, String>,
    pub pane_states: &'a mut HashMap<egui_tiles::TileId, PaneState>,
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

    pub fn resolve_unit(&self, signal: &daqcore::query::SignalRef) -> Option<&str> {
        resolve_signal_unit(
            signal,
            self.timeline,
            self.partitions,
            &self.query_engine.superdbcs,
        )
    }

    pub fn resolve_playhead_unit(&self, signal: &daqcore::query::SignalRef) -> Option<&str> {
        unit_at_playhead(
            signal,
            self.timeline.playhead_utc_ms,
            self.partitions,
            &self.query_engine.superdbcs,
        )
    }
}

pub fn line_plot_state(
    pane_states: &HashMap<egui_tiles::TileId, PaneState>,
    tile_id: egui_tiles::TileId,
) -> Option<&panes::line_plot::LinePlotState> {
    match pane_states.get(&tile_id) {
        Some(PaneState::LinePlot(state)) => Some(state),
        _ => None,
    }
}

pub fn line_plot_state_mut(
    pane_states: &mut HashMap<egui_tiles::TileId, PaneState>,
    tile_id: egui_tiles::TileId,
) -> &mut panes::line_plot::LinePlotState {
    if !matches!(pane_states.get(&tile_id), Some(PaneState::LinePlot(_))) {
        pane_states.insert(
            tile_id,
            PaneState::LinePlot(panes::line_plot::LinePlotState::default()),
        );
    }
    let Some(PaneState::LinePlot(state)) = pane_states.get_mut(&tile_id) else {
        unreachable!("just inserted LinePlot state");
    };
    state
}

pub fn scatter_plot_state_mut(
    pane_states: &mut HashMap<egui_tiles::TileId, PaneState>,
    tile_id: egui_tiles::TileId,
) -> &mut panes::scatter_plot::ScatterPlotState {
    if !matches!(pane_states.get(&tile_id), Some(PaneState::ScatterPlot(_))) {
        pane_states.insert(
            tile_id,
            PaneState::ScatterPlot(panes::scatter_plot::ScatterPlotState::default()),
        );
    }
    let Some(PaneState::ScatterPlot(state)) = pane_states.get_mut(&tile_id) else {
        unreachable!("just inserted ScatterPlot state");
    };
    state
}

fn lookup_unit_in_db<'a>(
    db: &'a daqcore::superdbc::database::Database,
    signal: &daqcore::query::SignalRef,
) -> Option<&'a str> {
    match signal {
        daqcore::query::SignalRef::Raw(raw) => {
            db.signal_by_raw_name(raw).map(|sig| sig.unit().trim())
        }
        daqcore::query::SignalRef::Canonical(canonical) => db
            .signal_by_canonical(canonical)
            .map(|sig| sig.unit().trim()),
    }
}

fn unit_at_playhead<'a>(
    signal: &daqcore::query::SignalRef,
    playhead_utc_ms: i64,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a str> {
    partitions
        .iter()
        .find(|part| part.start_utc_ms <= playhead_utc_ms && playhead_utc_ms <= part.end_utc_ms)
        .and_then(|part| superdbcs.get(&part.superdbc_hash))
        .and_then(|db| lookup_unit_in_db(db, signal))
}

pub fn resolve_signal_unit<'a>(
    signal: &daqcore::query::SignalRef,
    timeline: &model::TimelineViewport,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a str> {
    if let Some(unit) = unit_at_playhead(signal, timeline.playhead_utc_ms, partitions, superdbcs) {
        return Some(unit);
    }

    let has_window = timeline.end_utc_ms > timeline.start_utc_ms;
    for part in partitions {
        if has_window
            && (part.end_utc_ms < timeline.start_utc_ms || part.start_utc_ms > timeline.end_utc_ms)
        {
            continue;
        }
        if let Some(db) = superdbcs.get(&part.superdbc_hash)
            && let Some(unit) = lookup_unit_in_db(db, signal)
        {
            return Some(unit);
        }
    }
    None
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
            Pane::LinePlot { traces } => {
                panes::line_plot::show(ui, tile_id, traces, &mut self.ctx);
            }
            Pane::ScatterPlot(config) => {
                panes::scatter_plot::show(ui, tile_id, config, &mut self.ctx);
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
            Pane::LinePlot { .. } => "Line Plot".into(),
            Pane::ScatterPlot { .. } => "Scatter Plot".into(),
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
