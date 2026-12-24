use crate::{action, effect, host, undo};
use std::{
    collections::{HashMap, HashSet},
    num,
};

pub const MIN_ZOOM_FACTOR: f32 = 0.6;
pub const MAX_ZOOM_FACTOR: f32 = 2.0;
pub const DEFAULT_ZOOM_FACTOR: f32 = 1.0;
pub const DEFAULT_MAX_TILE_ENTRIES: num::NonZeroUsize = num::NonZeroUsize::new(1024).unwrap();
pub const DEFAULT_MAX_UNDO_DEPTH: num::NonZeroUsize = num::NonZeroUsize::new(64).unwrap();

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TimelineViewport {
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub playhead_utc_ms: i64,
    pub playing: bool,
    pub playback_rate: f32,
}

impl Default for TimelineViewport {
    fn default() -> Self {
        Self {
            start_utc_ms: 0,
            end_utc_ms: 0,
            playhead_utc_ms: 0,
            playing: false,
            playback_rate: 1.0,
        }
    }
}

impl TimelineViewport {
    pub fn set_range(&mut self, start_utc_ms: i64, end_utc_ms: i64) {
        let lo = start_utc_ms.min(end_utc_ms);
        let hi = start_utc_ms.max(end_utc_ms);
        self.start_utc_ms = lo;
        self.end_utc_ms = hi;
        self.playhead_utc_ms = self.playhead_utc_ms.clamp(lo, hi);
    }

    pub fn set_playhead(&mut self, utc_ms: i64) {
        self.playhead_utc_ms = utc_ms.clamp(self.start_utc_ms, self.end_utc_ms);
    }
}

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

/// Undoable domain state captured only when applying user actions.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoSnapshot {
    pub active_day: Option<String>,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub layout: egui_tiles::Tree<Pane>,
}

/// Platform-agnostic viewer state driven by Actions, HostEvents, and an Effect outbox.
#[derive(Debug)]
pub struct ViewerModel {
    pub active_day: Option<String>,
    pub local_catalog: daqcore::catalog::CatalogSnapshot,
    pub remote_catalog: Option<daqcore::catalog::CatalogSnapshot>,
    pub timeline: TimelineViewport,
    pub layout: egui_tiles::Tree<Pane>,
    pub query_engine: daqcore::query::engine::QueryEngine,
    pub undo: undo::UndoHistory<UndoSnapshot>,
    pub zoom_factor: f32,
    pub theme: action::ThemeKind,
    pub failed_tiles: HashMap<daqcore::query::tile::TileKey, String>,
    in_flight_tiles: HashSet<daqcore::query::tile::TileKey>,
    timeline_needs_fit: bool,
    needs_repaint: bool,
}

impl Default for ViewerModel {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_TILE_ENTRIES, DEFAULT_MAX_UNDO_DEPTH)
    }
}

impl ViewerModel {
    pub fn new(max_tile_entries: num::NonZeroUsize, max_undo_depth: num::NonZeroUsize) -> Self {
        Self {
            active_day: None,
            local_catalog: daqcore::catalog::CatalogSnapshot::default(),
            remote_catalog: None,
            timeline: TimelineViewport::default(),
            layout: egui_tiles::Tree::empty("daqviewer_layout"),
            query_engine: daqcore::query::engine::QueryEngine::new(max_tile_entries),
            undo: undo::UndoHistory::new(max_undo_depth),
            zoom_factor: DEFAULT_ZOOM_FACTOR,
            theme: action::ThemeKind::Light,
            failed_tiles: HashMap::new(),
            in_flight_tiles: HashSet::new(),
            timeline_needs_fit: false,
            needs_repaint: false,
        }
    }

    /// Collect partitions for the active day across local storage and any remote overlay.
    /// Local partitions take precedence when the same partition id exists in both catalogs.
    pub fn active_partitions(&self) -> Vec<daqcore::query::PartitionDescriptor> {
        let Some(day_id) = self.active_day.as_deref() else {
            return Vec::new();
        };

        let mut seen = HashSet::new();
        let mut partitions = Vec::new();

        for part in &self.local_catalog.partitions {
            if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
                partitions.push(part.descriptor.clone());
            }
        }

        if let Some(remote) = &self.remote_catalog {
            for part in &remote.partitions {
                if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
                    partitions.push(part.descriptor.clone());
                }
            }
        }

        partitions
    }

    /// Consume any pending repaint flag for demand-driven rendering.
    pub fn take_repaint_request(&mut self) -> bool {
        let repaint = self.needs_repaint || self.timeline.playing;
        self.needs_repaint = false;
        repaint
    }

    /// Apply one domain action, recording undo checkpoints and queueing host side effects.
    pub fn apply(&mut self, action: action::Action, _effects: &mut Vec<effect::Effect>) {
        match action {
            action::Action::SelectDay(day_id) => {
                if self.active_day.as_deref() == Some(day_id.as_str()) {
                    return;
                }
                self.record_undo();
                self.active_day = Some(day_id);
                self.failed_tiles.clear();
                self.timeline_needs_fit = true;
                self.fit_timeline_to_active_day();
                self.needs_repaint = true;
            }
            action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            } => {
                self.record_undo();
                self.timeline.set_range(start_utc_ms, end_utc_ms);
                self.timeline_needs_fit = false;
                self.needs_repaint = true;
            }
            action::Action::SetPlayhead(utc_ms) => {
                self.timeline.set_playhead(utc_ms);
                self.needs_repaint = true;
            }
            action::Action::SetPlaying(playing) => {
                self.timeline.playing = playing;
                self.needs_repaint = true;
            }
            action::Action::SetPlaybackRate(rate) => {
                if rate.is_finite() && rate > 0.0 {
                    self.timeline.playback_rate = rate;
                    self.needs_repaint = true;
                }
            }
            action::Action::AddTrace { pane_id, channel } => {
                if self.pane_traces(pane_id).is_none() {
                    return;
                }
                self.record_undo();
                if let Some(traces) = self.pane_traces_mut(pane_id) {
                    traces.push(channel);
                }
                self.needs_repaint = true;
            }
            action::Action::RemoveTrace {
                pane_id,
                channel_idx,
            } => {
                if !self
                    .pane_traces(pane_id)
                    .is_some_and(|traces| channel_idx < traces.len())
                {
                    return;
                }
                self.record_undo();
                if let Some(traces) = self.pane_traces_mut(pane_id) {
                    traces.remove(channel_idx);
                }
                self.needs_repaint = true;
            }
            action::Action::SetTheme(theme) => {
                self.theme = theme;
                self.needs_repaint = true;
            }
            action::Action::SetZoomFactor(factor) => {
                if factor.is_finite() {
                    self.zoom_factor = factor.clamp(MIN_ZOOM_FACTOR, MAX_ZOOM_FACTOR);
                    self.needs_repaint = true;
                }
            }
            action::Action::Undo => {
                let current = self.snapshot();
                if let Some(previous) = self.undo.undo(current) {
                    self.restore(previous);
                    self.needs_repaint = true;
                }
            }
            action::Action::Redo => {
                let current = self.snapshot();
                if let Some(next) = self.undo.redo(current) {
                    self.restore(next);
                    self.needs_repaint = true;
                }
            }
        }
    }

    /// Ingest an asynchronous host completion.
    pub fn on_host_event(&mut self, event: effect::HostEvent) {
        match event {
            effect::HostEvent::TileLoaded { key, series } => {
                self.in_flight_tiles.remove(&key);
                self.failed_tiles.remove(&key);
                self.query_engine.tile_cache.insert(key, series);
            }
            effect::HostEvent::TileFailed { key, error } => {
                self.in_flight_tiles.remove(&key);
                self.failed_tiles.insert(key, error);
            }
            effect::HostEvent::CatalogLoaded { source, snapshot } => {
                match source {
                    effect::CatalogSource::Local => self.local_catalog = snapshot,
                    effect::CatalogSource::Remote => self.remote_catalog = Some(snapshot),
                }
                self.failed_tiles.clear();
                self.sync_query_engine_assets();
                if self.timeline_needs_fit {
                    self.fit_timeline_to_active_day();
                }
            }
            effect::HostEvent::SuperDbcLoaded { sha256, database } => {
                self.query_engine.superdbcs.insert(sha256, *database);
            }
        }
        self.needs_repaint = true;
    }

    /// Query cached tiles for one signal over the active timeline and queue fetches for misses.
    pub fn query_signal(
        &mut self,
        signal: &daqcore::query::SignalRef,
        lod: daqcore::query::LodSelection,
        effects: &mut Vec<effect::Effect>,
    ) -> daqcore::query::QueryResult {
        let partitions = self.active_partitions();
        let request = daqcore::query::QueryRequest {
            signal,
            start_utc_ms: self.timeline.start_utc_ms,
            end_utc_ms: self.timeline.end_utc_ms,
            lod,
        };
        let result = self.query_engine.query(&partitions, &request);
        for key in &result.missing_tiles {
            if !self.failed_tiles.contains_key(key) && self.in_flight_tiles.insert(key.clone()) {
                effects.push(effect::Effect::FetchTile(key.clone()));
            }
        }
        result
    }

    /// Render the viewer layout and trigger repaints only when domain state demands it.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        custom_host: &mut dyn host::CustomPaneHost,
        _effects: &mut Vec<effect::Effect>,
    ) {
        // Use zoom_factor rather than pixels_per_point to preserve native HiDPI and browser DPR.
        ctx.set_zoom_factor(self.zoom_factor);

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.layout.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.heading("DAQ Viewer");
                    ui.label("No panes open yet.");
                });
            } else {
                let mut behavior = ViewerTileBehavior { custom_host };
                self.layout.ui(&mut behavior, ui);
            }
        });

        if self.take_repaint_request() {
            ctx.request_repaint();
        }
    }

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            active_day: self.active_day.clone(),
            start_utc_ms: self.timeline.start_utc_ms,
            end_utc_ms: self.timeline.end_utc_ms,
            layout: self.layout.clone(),
        }
    }

    fn restore(&mut self, snapshot: UndoSnapshot) {
        self.active_day = snapshot.active_day;
        self.timeline
            .set_range(snapshot.start_utc_ms, snapshot.end_utc_ms);
        self.timeline_needs_fit = false;
        self.layout = snapshot.layout;
    }

    fn record_undo(&mut self) {
        let snapshot = self.snapshot();
        self.undo.record(snapshot);
    }

    fn pane_traces(&self, pane_id: egui_tiles::TileId) -> Option<&[action::ChannelSpec]> {
        match self.layout.tiles.get(pane_id)? {
            egui_tiles::Tile::Pane(Pane::YtPlot { traces }) => Some(traces),
            egui_tiles::Tile::Pane(Pane::StateLane { channels }) => Some(channels),
            _ => None,
        }
    }

    fn pane_traces_mut(
        &mut self,
        pane_id: egui_tiles::TileId,
    ) -> Option<&mut Vec<action::ChannelSpec>> {
        match self.layout.tiles.get_mut(pane_id)? {
            egui_tiles::Tile::Pane(Pane::YtPlot { traces }) => Some(traces),
            egui_tiles::Tile::Pane(Pane::StateLane { channels }) => Some(channels),
            _ => None,
        }
    }

    fn fit_timeline_to_active_day(&mut self) {
        let partitions = self.active_partitions();
        let Some(first) = partitions.first() else {
            return;
        };
        let mut min_start = first.start_utc_ms;
        let mut max_end = first.end_utc_ms;
        for part in &partitions[1..] {
            min_start = min_start.min(part.start_utc_ms);
            max_end = max_end.max(part.end_utc_ms);
        }
        self.timeline.set_range(min_start, max_end);
        self.timeline.set_playhead(min_start);
        self.timeline_needs_fit = false;
    }

    fn sync_query_engine_assets(&mut self) {
        self.query_engine.assets.clear();
        if let Some(remote) = &self.remote_catalog {
            for (id, asset) in &remote.assets {
                self.query_engine.assets.insert(id.clone(), asset.clone());
            }
        }
        for (id, asset) in &self.local_catalog.assets {
            self.query_engine.assets.insert(id.clone(), asset.clone());
        }
    }
}

struct ViewerTileBehavior<'a> {
    custom_host: &'a mut dyn host::CustomPaneHost,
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
}

#[cfg(test)]
mod tests {
    use crate::{action, effect, host, model};

    #[derive(Default)]
    struct RecordingHost {
        rendered: Vec<(String, String)>,
    }

    impl host::CustomPaneHost for RecordingHost {
        fn show_custom_pane(&mut self, ui: &mut egui::Ui, kind: &str, id: &str) {
            self.rendered.push((kind.to_owned(), id.to_owned()));
            ui.label(kind);
        }
    }

    fn run_frame(
        ctx: &egui::Context,
        viewer: &mut model::ViewerModel,
        custom_host: &mut dyn host::CustomPaneHost,
        effects: &mut Vec<effect::Effect>,
    ) -> egui::FullOutput {
        ctx.run(egui::RawInput::default(), |ctx| {
            viewer.show(ctx, custom_host, effects);
        })
    }

    #[test]
    fn show_applies_zoom_factor_and_delegates_custom_panes() {
        let mut viewer = model::ViewerModel::default();
        let mut effects = Vec::new();
        viewer.apply(action::Action::SetZoomFactor(1.5), &mut effects);

        let mut tiles = egui_tiles::Tiles::default();
        let pane_id = tiles.insert_pane(model::Pane::Custom {
            kind: "Bootloader".to_owned(),
            id: "boot-1".to_owned(),
        });
        viewer.layout = egui_tiles::Tree::new("test_layout", pane_id, tiles);

        let ctx = egui::Context::default();
        let mut custom_host = RecordingHost::default();
        let _ = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        // egui applies set_zoom_factor on the following frame.
        let _ = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);

        assert_eq!(ctx.zoom_factor(), 1.5);
        assert_eq!(
            custom_host.rendered,
            vec![
                ("Bootloader".to_owned(), "boot-1".to_owned()),
                ("Bootloader".to_owned(), "boot-1".to_owned()),
            ]
        );
    }

    #[test]
    fn show_requests_repaint_only_on_demand() {
        let mut viewer = model::ViewerModel::default();
        let mut custom_host = host::NoopPaneHost;
        let mut effects = Vec::new();
        let ctx = egui::Context::default();

        // Warm up initial egui frame, then verify an idle frame does not keep repainting.
        let _ = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let idle = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let idle_delay = idle
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("root viewport output")
            .repaint_delay;
        assert!(
            !idle_delay.is_zero(),
            "idle frame should not request immediate repaint"
        );

        // A domain action should request a repaint on the next frame, then settle back to idle.
        viewer.apply(
            action::Action::SetTheme(action::ThemeKind::Dark),
            &mut effects,
        );
        let dirty = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let dirty_delay = dirty
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("root viewport output")
            .repaint_delay;
        assert!(
            dirty_delay.is_zero(),
            "dirty action should request immediate repaint"
        );

        // Run one more frame to let egui's internal repaint pass settle, then verify idle.
        let _ = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let settled = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let settled_delay = settled
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("root viewport output")
            .repaint_delay;
        assert!(
            !settled_delay.is_zero(),
            "frames after dirty frame should settle to idle (got {settled_delay:?})"
        );

        // Active playback should keep requesting repaints across consecutive frames.
        viewer.apply(action::Action::SetPlaying(true), &mut effects);
        let playing_1 = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        let playing_2 = run_frame(&ctx, &mut viewer, &mut custom_host, &mut effects);
        assert!(
            playing_1
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .expect("root viewport output")
                .repaint_delay
                .is_zero()
        );
        assert!(
            playing_2
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .expect("root viewport output")
                .repaint_delay
                .is_zero()
        );
    }
}
