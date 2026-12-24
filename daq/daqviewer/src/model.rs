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

#[cfg(test)]
mod tests {
    use crate::{action, effect, model};
    use std::num;

    fn test_model() -> model::ViewerModel {
        model::ViewerModel::new(
            num::NonZeroUsize::new(16).unwrap(),
            num::NonZeroUsize::new(8).unwrap(),
        )
    }

    fn partition(
        day_id: &str,
        id: &str,
        start_utc_ms: i64,
        end_utc_ms: i64,
    ) -> effect::PartitionSummary {
        effect::PartitionSummary {
            day_id: day_id.to_owned(),
            descriptor: daqcore::query::PartitionDescriptor {
                partition_id: id.to_owned(),
                asset_id: "per27".to_owned(),
                superdbc_hash: "dbc_a".to_owned(),
                start_utc_ms,
                end_utc_ms,
            },
            clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
        }
    }

    #[test]
    fn select_day_merges_overlay_fits_timeline_and_undoes() {
        let mut viewer = test_model();
        let mut effects = Vec::new();

        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Local,
            snapshot: effect::CatalogSnapshot {
                partitions: vec![partition("2026-04-01", "p1", 1_000, 5_000)],
                ..effect::CatalogSnapshot::default()
            },
        });
        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Remote,
            snapshot: effect::CatalogSnapshot {
                partitions: vec![
                    partition("2026-04-01", "p1", 9_999, 10_000),
                    partition("2026-04-01", "p2", 6_000, 12_000),
                ],
                ..effect::CatalogSnapshot::default()
            },
        });

        viewer.apply(
            action::Action::SelectDay("2026-04-01".to_owned()),
            &mut effects,
        );
        assert!(effects.is_empty());
        assert_eq!(viewer.active_day.as_deref(), Some("2026-04-01"));
        assert_eq!(viewer.timeline.start_utc_ms, 1_000);
        assert_eq!(viewer.timeline.end_utc_ms, 12_000);
        assert_eq!(viewer.timeline.playhead_utc_ms, 1_000);

        let active = viewer.active_partitions();
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].start_utc_ms, 1_000);

        viewer.apply(action::Action::Undo, &mut effects);
        assert_eq!(viewer.active_day, None);

        viewer.apply(action::Action::Redo, &mut effects);
        assert_eq!(viewer.active_day.as_deref(), Some("2026-04-01"));
        assert_eq!(viewer.timeline.end_utc_ms, 12_000);
    }

    #[test]
    fn add_and_remove_trace_record_undo_only_on_valid_edits() {
        let mut viewer = test_model();
        let mut effects = Vec::new();

        let mut tiles = egui_tiles::Tiles::default();
        let plot_id = tiles.insert_pane(model::Pane::YtPlot { traces: Vec::new() });
        let map_id = tiles.insert_pane(model::Pane::GpsMap { color: None });
        let root = tiles.insert_tab_tile(vec![plot_id, map_id]);
        viewer.layout = egui_tiles::Tree::new("test_tree", root, tiles);

        viewer.apply(
            action::Action::AddTrace {
                pane_id: map_id,
                channel: action::ChannelSpec::raw("pack.voltage"),
            },
            &mut effects,
        );
        assert!(!viewer.undo.can_undo());

        viewer.apply(
            action::Action::AddTrace {
                pane_id: plot_id,
                channel: action::ChannelSpec::raw("pack.voltage"),
            },
            &mut effects,
        );
        assert_eq!(viewer.undo.undo_len(), 1);

        viewer.apply(
            action::Action::RemoveTrace {
                pane_id: plot_id,
                channel_idx: 5,
            },
            &mut effects,
        );
        assert_eq!(viewer.undo.undo_len(), 1);

        viewer.apply(
            action::Action::RemoveTrace {
                pane_id: plot_id,
                channel_idx: 0,
            },
            &mut effects,
        );
        assert_eq!(viewer.undo.undo_len(), 2);

        viewer.apply(action::Action::Undo, &mut effects);
        let Some(egui_tiles::Tile::Pane(model::Pane::YtPlot { traces })) =
            viewer.layout.tiles.get(plot_id)
        else {
            panic!("expected YtPlot pane");
        };
        assert_eq!(traces.len(), 1);
        assert_eq!(
            traces[0].signal,
            daqcore::query::SignalRef::Raw("pack.voltage".to_owned())
        );
    }

    #[test]
    fn domain_actions_emit_expected_effects() {
        let mut viewer = test_model();
        let mut effects = Vec::new();

        let asset = daqcore::asset::Asset::new("thermals_bench", "Thermals Bench");
        viewer.apply(action::Action::UpsertAsset(asset.clone()), &mut effects);
        viewer.apply(
            action::Action::SaveOffline("2026-04-01".to_owned()),
            &mut effects,
        );
        viewer.apply(
            action::Action::CopyOrDownload {
                title: "Share Link".to_owned(),
                filename: "share.txt".to_owned(),
                mime: "text/plain",
                bytes: b"http://10.0.0.1".to_vec(),
            },
            &mut effects,
        );

        assert_eq!(effects.len(), 3);
        assert_eq!(
            effects[0],
            effect::Effect::SaveCatalogMutation(effect::CatalogMutation::UpsertAsset(asset))
        );
        assert_eq!(
            effects[1],
            effect::Effect::SaveOffline("2026-04-01".to_owned())
        );
        assert!(matches!(effects[2], effect::Effect::CopyOrDownload { .. }));
    }

    #[test]
    fn query_signal_deduplicates_fetches_and_serves_loaded_tiles() {
        let mut viewer = test_model();
        let mut effects = Vec::new();

        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Local,
            snapshot: effect::CatalogSnapshot {
                partitions: vec![partition("2026-04-01", "p1", 1_000, 10_000)],
                ..effect::CatalogSnapshot::default()
            },
        });
        viewer.apply(
            action::Action::SelectDay("2026-04-01".to_owned()),
            &mut effects,
        );

        let signal = daqcore::query::SignalRef::Raw("pack.voltage".to_owned());
        let first = viewer.query_signal(&signal, daqcore::query::LodSelection::Auto, &mut effects);
        assert!(first.series.is_none());
        assert_eq!(effects.len(), 1);

        let expected_key = daqcore::query::tile::TileKey {
            partition_id: "p1".to_owned(),
            signal_key: "pack.voltage".to_owned(),
            lod: daqcore::series::LodTier::FullRes,
        };
        assert_eq!(effects[0], effect::Effect::FetchTile(expected_key.clone()));
        assert!(viewer.is_tile_in_flight(&expected_key));

        effects.clear();
        let second = viewer.query_signal(&signal, daqcore::query::LodSelection::Auto, &mut effects);
        assert!(second.series.is_none());
        assert!(effects.is_empty());

        viewer.on_host_event(effect::HostEvent::TileFailed {
            key: expected_key.clone(),
            error: "timeout".to_owned(),
        });
        assert!(!viewer.is_tile_in_flight(&expected_key));

        let retried =
            viewer.query_signal(&signal, daqcore::query::LodSelection::Auto, &mut effects);
        assert!(retried.series.is_none());
        assert_eq!(
            effects,
            vec![effect::Effect::FetchTile(expected_key.clone())]
        );

        let series = daqcore::series::SignalSeries::Raw(vec![daqcore::series::RawSample {
            utc_ms: 2_000,
            value: 520.5,
        }]);
        viewer.on_host_event(effect::HostEvent::TileLoaded {
            key: expected_key.clone(),
            series: series.clone(),
        });
        assert!(!viewer.is_tile_in_flight(&expected_key));

        effects.clear();
        let loaded = viewer.query_signal(&signal, daqcore::query::LodSelection::Auto, &mut effects);
        assert!(effects.is_empty());
        assert_eq!(loaded.series, Some(series));
    }

    #[test]
    fn zoom_clamps_and_repaint_is_demand_driven() {
        let mut viewer = test_model();
        let mut effects = Vec::new();

        assert!(!viewer.take_repaint_request());

        viewer.apply(action::Action::SetZoomFactor(5.0), &mut effects);
        assert_eq!(viewer.zoom_factor, model::MAX_ZOOM_FACTOR);
        assert!(viewer.take_repaint_request());
        assert!(!viewer.take_repaint_request());

        viewer.apply(action::Action::SetZoomFactor(0.1), &mut effects);
        assert_eq!(viewer.zoom_factor, model::MIN_ZOOM_FACTOR);
        assert!(viewer.take_repaint_request());

        viewer.apply(action::Action::SetZoomFactor(f32::NAN), &mut effects);
        assert_eq!(viewer.zoom_factor, model::MIN_ZOOM_FACTOR);
        assert!(!viewer.take_repaint_request());

        viewer.apply(action::Action::SetPlaying(true), &mut effects);
        assert!(viewer.take_repaint_request());
        assert!(viewer.take_repaint_request());
    }

    #[test]
    fn layout_tree_round_trips_through_serde_json() {
        let mut tiles = egui_tiles::Tiles::default();
        let plot = tiles.insert_pane(model::Pane::YtPlot {
            traces: vec![action::ChannelSpec::canonical("pack.voltage")],
        });
        let custom = tiles.insert_pane(model::Pane::Custom {
            kind: "bootloader".to_owned(),
            id: "main".to_owned(),
        });
        let root = tiles.insert_horizontal_tile(vec![plot, custom]);
        let tree = egui_tiles::Tree::new("layout", root, tiles);

        let json = serde_json::to_string(&tree).unwrap();
        let decoded: egui_tiles::Tree<model::Pane> = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, tree);
    }
}
