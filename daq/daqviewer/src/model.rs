use crate::{action, effect, undo};
use std::{collections::HashSet, num};

pub const MIN_ZOOM_FACTOR: f32 = 0.6;
pub const MAX_ZOOM_FACTOR: f32 = 2.0;
pub const DEFAULT_ZOOM_FACTOR: f32 = 1.0;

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
        let (lo, hi) = if start_utc_ms <= end_utc_ms {
            (start_utc_ms, end_utc_ms)
        } else {
            (end_utc_ms, start_utc_ms)
        };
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
    pub timeline: TimelineViewport,
    pub layout: egui_tiles::Tree<Pane>,
}

/// Platform-agnostic viewer state driven by Actions, HostEvents, and an Effect outbox.
#[derive(Debug)]
pub struct ViewerModel {
    pub active_day: Option<String>,
    pub local_catalog: effect::CatalogSnapshot,
    pub remote_catalog: Option<effect::CatalogSnapshot>,
    pub timeline: TimelineViewport,
    pub layout: egui_tiles::Tree<Pane>,
    pub overlay: Option<action::OverlayModal>,
    pub query_engine: daqcore::query::engine::QueryEngine,
    pub undo: undo::UndoHistory<UndoSnapshot>,
    pub zoom_factor: f32,
    pub theme: action::ThemeKind,
    pub last_export_result: Option<Result<String, String>>,
    in_flight_tiles: HashSet<daqcore::query::tile::TileKey>,
    needs_repaint: bool,
}

impl ViewerModel {
    pub fn new(max_tile_entries: num::NonZeroUsize, max_undo_depth: num::NonZeroUsize) -> Self {
        Self {
            active_day: None,
            local_catalog: effect::CatalogSnapshot::default(),
            remote_catalog: None,
            timeline: TimelineViewport::default(),
            layout: egui_tiles::Tree::empty("daqviewer_layout"),
            overlay: None,
            query_engine: daqcore::query::engine::QueryEngine::new(max_tile_entries),
            undo: undo::UndoHistory::new(max_undo_depth),
            zoom_factor: DEFAULT_ZOOM_FACTOR,
            theme: action::ThemeKind::Light,
            last_export_result: None,
            in_flight_tiles: HashSet::new(),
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

    pub fn is_tile_in_flight(&self, key: &daqcore::query::tile::TileKey) -> bool {
        self.in_flight_tiles.contains(key)
    }

    /// Consume any pending repaint flag for demand-driven rendering.
    pub fn take_repaint_request(&mut self) -> bool {
        let repaint = self.needs_repaint || self.timeline.playing;
        self.needs_repaint = false;
        repaint
    }

    /// Apply one domain action, recording undo checkpoints and queueing host side effects.
    pub fn apply(&mut self, action: action::Action, effects: &mut Vec<effect::Effect>) {
        match action {
            action::Action::SelectDay(day_id) => {
                if self.active_day.as_deref() == Some(day_id.as_str()) {
                    return;
                }
                self.record_undo();
                self.active_day = Some(day_id);
                self.fit_timeline_to_active_day();
                self.needs_repaint = true;
            }
            action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            } => {
                self.record_undo();
                self.timeline.set_range(start_utc_ms, end_utc_ms);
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
            action::Action::AddTrace { pane_id, channel } => {
                if !self.pane_supports_traces(pane_id) {
                    return;
                }
                self.record_undo();
                if let Some(egui_tiles::Tile::Pane(pane)) = self.layout.tiles.get_mut(pane_id) {
                    match pane {
                        Pane::YtPlot { traces } => traces.push(channel),
                        Pane::StateLane { channels } => channels.push(channel),
                        Pane::XyScatter { .. } | Pane::GpsMap { .. } | Pane::Custom { .. } => {}
                    }
                }
                self.needs_repaint = true;
            }
            action::Action::RemoveTrace {
                pane_id,
                channel_idx,
            } => {
                if !self.pane_has_trace(pane_id, channel_idx) {
                    return;
                }
                self.record_undo();
                if let Some(egui_tiles::Tile::Pane(pane)) = self.layout.tiles.get_mut(pane_id) {
                    match pane {
                        Pane::YtPlot { traces } => {
                            traces.remove(channel_idx);
                        }
                        Pane::StateLane { channels } => {
                            channels.remove(channel_idx);
                        }
                        Pane::XyScatter { .. } | Pane::GpsMap { .. } | Pane::Custom { .. } => {}
                    }
                }
                self.needs_repaint = true;
            }
            action::Action::UpsertAnnotation(annotation) => {
                effects.push(effect::Effect::SaveCatalogMutation(
                    effect::CatalogMutation::UpsertAnnotation(annotation),
                ));
                self.needs_repaint = true;
            }
            action::Action::DeleteAnnotation(annotation_id) => {
                effects.push(effect::Effect::SaveCatalogMutation(
                    effect::CatalogMutation::DeleteAnnotation { annotation_id },
                ));
                self.needs_repaint = true;
            }
            action::Action::UpsertAsset(asset) => {
                effects.push(effect::Effect::SaveCatalogMutation(
                    effect::CatalogMutation::UpsertAsset(asset),
                ));
                self.needs_repaint = true;
            }
            action::Action::UpsertFormula(formula) => {
                effects.push(effect::Effect::SaveCatalogMutation(
                    effect::CatalogMutation::UpsertFormula(formula),
                ));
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
            action::Action::OpenOverlay(modal) => {
                self.overlay = Some(modal);
                self.needs_repaint = true;
            }
            action::Action::CloseOverlay => {
                self.overlay = None;
                self.needs_repaint = true;
            }
            action::Action::SubmitExport(request) => {
                effects.push(effect::Effect::RunFullResExport(request));
                self.needs_repaint = true;
            }
            action::Action::ConfirmCloudPush(selection) => {
                effects.push(effect::Effect::RunCloudPush(selection));
                self.needs_repaint = true;
            }
            action::Action::SaveOffline(day_id) => {
                effects.push(effect::Effect::SaveOffline(day_id));
                self.needs_repaint = true;
            }
            action::Action::CopyOrDownload {
                title,
                filename,
                mime,
                bytes,
            } => {
                effects.push(effect::Effect::CopyOrDownload {
                    title,
                    filename,
                    mime,
                    bytes,
                });
                self.needs_repaint = true;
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

    /// Ingest an asynchronous host completion or live telemetry update.
    pub fn on_host_event(&mut self, event: effect::HostEvent) {
        match event {
            effect::HostEvent::TileLoaded { key, series } => {
                self.in_flight_tiles.remove(&key);
                self.query_engine.tile_cache.insert(key, series);
            }
            effect::HostEvent::TileFailed { key, .. } => {
                self.in_flight_tiles.remove(&key);
            }
            effect::HostEvent::CatalogLoaded { source, snapshot } => {
                match source {
                    effect::CatalogSource::Local => self.local_catalog = snapshot,
                    effect::CatalogSource::Remote => self.remote_catalog = Some(snapshot),
                }
                self.sync_query_engine_assets();
            }
            effect::HostEvent::SuperDbcLoaded { sha256, database } => {
                self.query_engine.superdbcs.insert(sha256, *database);
            }
            effect::HostEvent::LiveSamplesArrived { key, series } => {
                self.query_engine.tile_cache.insert(key, series);
            }
            effect::HostEvent::ExportFinished { result } => {
                self.last_export_result = Some(result);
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
            if self.in_flight_tiles.insert(key.clone()) {
                effects.push(effect::Effect::FetchTile(key.clone()));
            }
        }
        result
    }

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            active_day: self.active_day.clone(),
            timeline: self.timeline.clone(),
            layout: self.layout.clone(),
        }
    }

    fn restore(&mut self, snapshot: UndoSnapshot) {
        self.active_day = snapshot.active_day;
        self.timeline = snapshot.timeline;
        self.layout = snapshot.layout;
    }

    fn record_undo(&mut self) {
        let snapshot = self.snapshot();
        self.undo.record(snapshot);
    }

    fn pane_supports_traces(&self, pane_id: egui_tiles::TileId) -> bool {
        matches!(
            self.layout.tiles.get(pane_id),
            Some(egui_tiles::Tile::Pane(
                Pane::YtPlot { .. } | Pane::StateLane { .. }
            ))
        )
    }

    fn pane_has_trace(&self, pane_id: egui_tiles::TileId, channel_idx: usize) -> bool {
        match self.layout.tiles.get(pane_id) {
            Some(egui_tiles::Tile::Pane(Pane::YtPlot { traces })) => channel_idx < traces.len(),
            Some(egui_tiles::Tile::Pane(Pane::StateLane { channels })) => {
                channel_idx < channels.len()
            }
            _ => false,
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
