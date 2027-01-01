use crate::{action, effect, host, model, panes, ui};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    LinePlot { traces: Vec<action::ChannelSpec> },
    ScatterPlot(panes::scatter_plot::ScatterPlot),
    GpsPlot(panes::gps_plot::GpsPlot),
    StateLane { channels: Vec<action::ChannelSpec> },
    Custom { kind: String, id: String },
}

#[derive(Clone, Copy)]
pub struct PaneOption {
    pub label: &'static str,
    pub build: fn() -> Pane,
}

impl Pane {
    pub const STANDARD_OPTIONS: [PaneOption; 4] = [
        PaneOption {
            label: "Line Plot",
            build: Self::line_plot,
        },
        PaneOption {
            label: "Scatter Plot",
            build: Self::scatter_plot,
        },
        PaneOption {
            label: "GPS Plot",
            build: Self::gps_plot,
        },
        PaneOption {
            label: "State Lane",
            build: Self::state_lane,
        },
    ];

    pub fn line_plot() -> Self {
        Self::LinePlot { traces: Vec::new() }
    }

    pub fn scatter_plot() -> Self {
        Self::ScatterPlot(panes::scatter_plot::ScatterPlot::default())
    }

    pub fn gps_plot() -> Self {
        Self::GpsPlot(panes::gps_plot::GpsPlot::default())
    }

    pub fn state_lane() -> Self {
        Self::StateLane {
            channels: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct PaneStates {
    pub line_plot: HashMap<egui_tiles::TileId, panes::line_plot::LinePlotState>,
    pub scatter_plot: HashMap<egui_tiles::TileId, panes::scatter_plot::ScatterPlotState>,
    pub gps_plot: HashMap<egui_tiles::TileId, panes::gps_plot::GpsPlotState>,
    pub state_lane: HashMap<egui_tiles::TileId, panes::state_lane::StateLaneState>,
}

impl PaneStates {
    pub fn remove(&mut self, tile_id: egui_tiles::TileId) {
        self.line_plot.remove(&tile_id);
        self.scatter_plot.remove(&tile_id);
        self.gps_plot.remove(&tile_id);
        self.state_lane.remove(&tile_id);
    }

    pub fn retain_tiles(&mut self, tiles: &egui_tiles::Tiles<Pane>) {
        self.line_plot.retain(|id, _| tiles.get(*id).is_some());
        self.scatter_plot.retain(|id, _| tiles.get(*id).is_some());
        self.gps_plot.retain(|id, _| tiles.get(*id).is_some());
        self.state_lane.retain(|id, _| tiles.get(*id).is_some());
    }
}

pub struct PaneContext<'a> {
    pub timeline: &'a model::TimelineViewport,
    pub theme: ui::theme::Theme,
    pub partitions: &'a [daqcore::query::PartitionDescriptor],
    pub query_engine: &'a mut daqcore::query::engine::QueryEngine,
    pub tile_states: &'a mut HashMap<daqcore::query::tile::TileKey, model::LoadState>,
    pub effects: &'a mut Vec<effect::Effect>,
    pub pending_actions: &'a mut Vec<action::Action>,
}

impl PaneContext<'_> {
    pub fn query_signal(
        &mut self,
        signal: &daqcore::query::SignalRef,
        lod: daqcore::query::LodSelection,
    ) -> daqcore::query::QueryResult {
        self.query_signal_range(
            signal,
            self.timeline.start_utc_ms,
            self.timeline.end_utc_ms,
            lod,
        )
    }

    pub fn query_signal_range(
        &mut self,
        signal: &daqcore::query::SignalRef,
        start_utc_ms: i64,
        end_utc_ms: i64,
        lod: daqcore::query::LodSelection,
    ) -> daqcore::query::QueryResult {
        let request = daqcore::query::QueryRequest {
            signal,
            start_utc_ms,
            end_utc_ms,
            lod,
        };
        let result = self.query_engine.query(self.partitions, &request);
        model::enqueue_missing_tiles(&result.missing_tiles, self.tile_states, self.effects);
        result
    }

    pub fn show_tile_load_status<'a>(
        &self,
        ui: &mut egui::Ui,
        results: impl IntoIterator<Item = &'a daqcore::query::QueryResult>,
    ) {
        let mut loading = false;
        let mut has_failed = false;
        for res in results {
            for key in &res.missing_tiles {
                match self.tile_states.get(key) {
                    Some(model::LoadState::InFlight) => loading = true,
                    Some(model::LoadState::Failed(_)) => has_failed = true,
                    None => {}
                }
            }
        }
        if loading {
            ui.label(egui::RichText::new("Loading...").italics().small().weak());
        }
        if has_failed {
            ui.label(
                egui::RichText::new("Tile load failed")
                    .italics()
                    .small()
                    .color(self.theme.palette().fault_error),
            );
        }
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
        signal_at_playhead(
            signal,
            self.timeline.playhead_utc_ms,
            self.partitions,
            &self.query_engine.superdbcs,
        )
        .map(|sig| sig.unit().trim())
    }

    pub fn resolve_fault_priority(
        &self,
        signal: &daqcore::query::SignalRef,
    ) -> Option<daqcore::superdbc::message::FaultPriority> {
        resolve_signal_def(
            signal,
            self.timeline,
            self.partitions,
            &self.query_engine.superdbcs,
        )
        .and_then(daqcore::superdbc::message::SignalDefinition::fault_priority)
    }
}

fn lookup_signal_in_db<'a>(
    db: &'a daqcore::superdbc::database::Database,
    signal: &daqcore::query::SignalRef,
) -> Option<&'a daqcore::superdbc::message::SignalDefinition> {
    match signal {
        daqcore::query::SignalRef::Raw(raw) => db.signal_by_raw_name(raw),
        daqcore::query::SignalRef::Canonical(canonical) => db.signal_by_canonical(canonical),
    }
}

fn signal_at_playhead<'a>(
    signal: &daqcore::query::SignalRef,
    playhead_utc_ms: i64,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a daqcore::superdbc::message::SignalDefinition> {
    partitions
        .iter()
        .find(|part| part.start_utc_ms <= playhead_utc_ms && playhead_utc_ms <= part.end_utc_ms)
        .and_then(|part| superdbcs.get(&part.superdbc_hash))
        .and_then(|db| lookup_signal_in_db(db, signal))
}

fn resolve_signal_def<'a>(
    signal: &daqcore::query::SignalRef,
    timeline: &model::TimelineViewport,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a daqcore::superdbc::message::SignalDefinition> {
    if let Some(def) = signal_at_playhead(signal, timeline.playhead_utc_ms, partitions, superdbcs) {
        return Some(def);
    }

    let has_window = timeline.end_utc_ms > timeline.start_utc_ms;
    for part in partitions {
        if has_window
            && (part.end_utc_ms < timeline.start_utc_ms || part.start_utc_ms > timeline.end_utc_ms)
        {
            continue;
        }
        if let Some(db) = superdbcs.get(&part.superdbc_hash)
            && let Some(def) = lookup_signal_in_db(db, signal)
        {
            return Some(def);
        }
    }
    None
}

pub fn resolve_signal_unit<'a>(
    signal: &daqcore::query::SignalRef,
    timeline: &model::TimelineViewport,
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &'a HashMap<String, daqcore::superdbc::database::Database>,
) -> Option<&'a str> {
    resolve_signal_def(signal, timeline, partitions, superdbcs).map(|sig| sig.unit().trim())
}

pub struct ViewerTileBehavior<'a> {
    pub custom_host: &'a mut dyn host::CustomPaneHost,
    pub pane_states: &'a mut PaneStates,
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
                let state = self.pane_states.line_plot.entry(tile_id).or_default();
                panes::line_plot::show(ui, tile_id, traces, state, &mut self.ctx);
            }
            Pane::ScatterPlot(config) => {
                let state = self.pane_states.scatter_plot.entry(tile_id).or_default();
                panes::scatter_plot::show(ui, tile_id, config, state, &mut self.ctx);
            }
            Pane::GpsPlot(config) => {
                let state = self.pane_states.gps_plot.entry(tile_id).or_default();
                panes::gps_plot::show(ui, tile_id, config, state, &mut self.ctx);
            }
            Pane::StateLane { channels } => {
                let state = self.pane_states.state_lane.entry(tile_id).or_default();
                panes::state_lane::show(ui, tile_id, channels, state, &mut self.ctx);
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
            Pane::GpsPlot { .. } => "GPS Plot".into(),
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
