#[cfg(test)]
mod tests;

use crate::{action, effect, host, pane, panes, ui, undo};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem, num,
};

pub const MIN_ZOOM_FACTOR: f32 = 0.6;
pub const MAX_ZOOM_FACTOR: f32 = 2.0;
pub const DEFAULT_ZOOM_FACTOR: f32 = 1.0;
const MAX_PLAYBACK_DT_SECS: f32 = 0.25;
const SUPERDBC_HASH_PREVIEW_LEN: usize = 12;
const EMPTY_STATE_BUTTON_WIDTH: f32 = 160.0;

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
        if lo == hi {
            self.playing = false;
        }
    }

    pub fn set_playhead(&mut self, utc_ms: i64) {
        self.playhead_utc_ms = utc_ms.clamp(self.start_utc_ms, self.end_utc_ms);
    }

    pub fn partition_bounds(
        &self,
        partitions: &[daqcore::query::PartitionDescriptor],
    ) -> (i64, i64) {
        self.union_bounds(
            partitions
                .iter()
                .map(|part| (part.start_utc_ms, part.end_utc_ms)),
        )
    }

    pub fn union_bounds(&self, ranges: impl IntoIterator<Item = (i64, i64)>) -> (i64, i64) {
        let mut acc =
            (self.end_utc_ms > self.start_utc_ms).then_some((self.start_utc_ms, self.end_utc_ms));
        for (start, end) in ranges {
            acc = Some(match acc {
                Some((lo, hi)) => (lo.min(start), hi.max(end)),
                None => (start, end),
            });
        }
        acc.unwrap_or((self.start_utc_ms, self.end_utc_ms))
    }

    pub fn clamped_range(ideal_start: i64, span: i64, bounds: (i64, i64)) -> (i64, i64) {
        let max_start = bounds.1.saturating_sub(span).max(bounds.0);
        let start = ideal_start.clamp(bounds.0, max_start);
        (start, start.saturating_add(span))
    }

    pub fn panned_range(current: (i64, i64), delta_ms: i64, bounds: (i64, i64)) -> (i64, i64) {
        let span = current.1.saturating_sub(current.0);
        Self::clamped_range(current.0.saturating_add(delta_ms), span, bounds)
    }

    pub fn zoomed_range(
        current: (i64, i64),
        anchor_utc_ms: i64,
        scale: f64,
        min_span_ms: i64,
        bounds: (i64, i64),
    ) -> (i64, i64) {
        let day_span = bounds.1.saturating_sub(bounds.0).max(min_span_ms);
        let current_span = current
            .1
            .saturating_sub(current.0)
            .clamp(min_span_ms, day_span);
        let target_span = ((current_span as f64) * scale)
            .round()
            .clamp(min_span_ms as f64, day_span as f64) as i64;
        let anchor_ratio = ((anchor_utc_ms.saturating_sub(current.0)) as f64 / current_span as f64)
            .clamp(0.0, 1.0);
        let ideal_start =
            anchor_utc_ms.saturating_sub(((target_span as f64) * anchor_ratio).round() as i64);
        Self::clamped_range(ideal_start, target_span, bounds)
    }
}

/// Undoable domain state captured only when applying user actions.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoSnapshot {
    pub active_day: Option<String>,
    pub start_utc_ms: i64,
    pub end_utc_ms: i64,
    pub layout: egui_tiles::Tree<pane::Pane>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState {
    InFlight,
    Failed(String),
}

impl LoadState {
    fn error(&self) -> Option<&str> {
        match self {
            Self::InFlight => None,
            Self::Failed(err) => Some(err.as_str()),
        }
    }
}

/// Platform-agnostic viewer state driven by Actions, HostEvents, and an Effect outbox.
#[derive(Debug)]
pub struct ViewerModel {
    pub active_day: Option<String>,
    pub local_catalog: daqcore::catalog::CatalogSnapshot,
    pub remote_catalog: Option<daqcore::catalog::CatalogSnapshot>,
    pub timeline: TimelineViewport,
    pub layout: egui_tiles::Tree<pane::Pane>,
    pub overlay: Option<ui::overlay::Modal>,
    pub query_engine: daqcore::query::engine::QueryEngine,
    pub undo: undo::UndoHistory<UndoSnapshot>,
    pub zoom_factor: f32,
    pub theme: ui::theme::Theme,
    pub tile_states: HashMap<daqcore::query::tile::TileKey, LoadState>,
    superdbc_states: BTreeMap<String, LoadState>,
    catalog_errors: BTreeMap<effect::CatalogSource, String>,
    top_bar: ui::top_bar::TopBar,
    pane_states: pane::PaneStates,
    timeline_bar: ui::timeline_bar::TimelineBar,
    next_custom_pane_id: u64,
    timeline_needs_fit: bool,
    needs_repaint: bool,
}

impl ViewerModel {
    pub fn new(max_tile_entries: num::NonZeroUsize, max_undo_depth: num::NonZeroUsize) -> Self {
        Self {
            active_day: None,
            local_catalog: daqcore::catalog::CatalogSnapshot::default(),
            remote_catalog: None,
            timeline: TimelineViewport::default(),
            layout: egui_tiles::Tree::empty(egui::Id::unique("daqviewer_layout")),
            overlay: None,
            query_engine: daqcore::query::engine::QueryEngine::new(max_tile_entries),
            undo: undo::UndoHistory::new(max_undo_depth),
            zoom_factor: DEFAULT_ZOOM_FACTOR,
            theme: ui::theme::Theme::Light,
            tile_states: HashMap::new(),
            superdbc_states: BTreeMap::new(),
            catalog_errors: BTreeMap::new(),
            top_bar: ui::top_bar::TopBar::default(),
            pane_states: pane::PaneStates::default(),
            timeline_bar: ui::timeline_bar::TimelineBar::default(),
            next_custom_pane_id: 1,
            timeline_needs_fit: false,
            needs_repaint: false,
        }
    }

    /// Collect partition summaries for the active day, with local entries taking precedence.
    pub fn active_partition_summaries(&self) -> Vec<daqcore::catalog::PartitionSummary> {
        let Some(day_id) = self.active_day.as_deref() else {
            return Vec::new();
        };

        let mut seen = HashSet::new();
        let mut summaries = Vec::new();

        for part in &self.local_catalog.partitions {
            if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
                summaries.push(part.clone());
            }
        }

        if let Some(remote) = &self.remote_catalog {
            for part in &remote.partitions {
                if part.day_id == day_id && seen.insert(part.descriptor.partition_id.as_str()) {
                    summaries.push(part.clone());
                }
            }
        }

        summaries.sort_by(|a, b| {
            a.descriptor
                .start_utc_ms
                .cmp(&b.descriptor.start_utc_ms)
                .then_with(|| a.descriptor.end_utc_ms.cmp(&b.descriptor.end_utc_ms))
                .then_with(|| a.descriptor.partition_id.cmp(&b.descriptor.partition_id))
        });
        summaries
    }

    /// Collect partitions for the active day across local storage and any remote overlay.
    /// Local partitions take precedence when the same partition id exists in both catalogs.
    pub fn active_partitions(&self) -> Vec<daqcore::query::PartitionDescriptor> {
        self.active_partition_summaries()
            .into_iter()
            .map(|part| part.descriptor)
            .collect()
    }

    pub fn clock_confidence_at(
        &self,
        utc_ms: i64,
    ) -> Option<daqcore::ingest::clock::ClockConfidence> {
        let day_id = self.active_day.as_deref()?;
        let matches = |part: &&daqcore::catalog::PartitionSummary| {
            part.day_id == day_id
                && part.descriptor.start_utc_ms <= utc_ms
                && utc_ms <= part.descriptor.end_utc_ms
        };
        // Check local first so local provenance wins over remote on duplicate partition IDs.
        self.local_catalog
            .partitions
            .iter()
            .find(matches)
            .or_else(|| {
                self.remote_catalog
                    .as_ref()
                    .and_then(|remote| remote.partitions.iter().find(matches))
            })
            .map(|part| part.clock_confidence)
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
                self.clear_failed_loads();
                self.timeline.playing = false;
                self.timeline.set_range(0, 0);
                self.timeline_needs_fit = true;
                self.fit_timeline_to_active_day();
                self.needs_repaint = true;
            }
            action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            } => {
                let lo = start_utc_ms.min(end_utc_ms);
                let hi = start_utc_ms.max(end_utc_ms);
                self.timeline_needs_fit = false;
                if lo != self.timeline.start_utc_ms || hi != self.timeline.end_utc_ms {
                    self.record_undo();
                    self.timeline.set_range(lo, hi);
                    self.needs_repaint = true;
                }
            }
            action::Action::PreviewViewport {
                start_utc_ms,
                end_utc_ms,
            } => {
                let lo = start_utc_ms.min(end_utc_ms);
                let hi = start_utc_ms.max(end_utc_ms);
                self.timeline_needs_fit = false;
                if lo != self.timeline.start_utc_ms || hi != self.timeline.end_utc_ms {
                    self.timeline.set_range(lo, hi);
                    self.needs_repaint = true;
                }
            }
            action::Action::SetPlayhead(utc_ms) => {
                self.timeline.set_playhead(utc_ms);
                self.needs_repaint = true;
            }
            action::Action::SetPlaying(playing) => {
                let has_range = self.timeline.end_utc_ms > self.timeline.start_utc_ms;
                if playing && has_range && self.timeline.playhead_utc_ms >= self.timeline.end_utc_ms
                {
                    self.timeline.playhead_utc_ms = self.timeline.start_utc_ms;
                }
                self.timeline.playing = playing && has_range;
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
                if self
                    .pane_traces(pane_id)
                    .is_none_or(|traces| channel_idx >= traces.len())
                {
                    return;
                }
                self.record_undo();
                if let Some(traces) = self.pane_traces_mut(pane_id) {
                    traces.remove(channel_idx);
                }
                self.needs_repaint = true;
            }
            action::Action::SetScatterChannel {
                pane_id,
                slot,
                channel,
            } => {
                let Some(plot) = self.pane_scatter(pane_id) else {
                    return;
                };
                let current = match slot {
                    action::ScatterSlot::X => &plot.x,
                    action::ScatterSlot::Y => &plot.y,
                    action::ScatterSlot::Color => &plot.color,
                };
                if current == &channel {
                    return;
                }
                self.record_undo();
                if let Some(plot) = self.pane_scatter_mut(pane_id) {
                    match slot {
                        action::ScatterSlot::X => plot.x = channel,
                        action::ScatterSlot::Y => plot.y = channel,
                        action::ScatterSlot::Color => plot.color = channel,
                    }
                }
                self.needs_repaint = true;
            }
            action::Action::SetScatterOptions {
                pane_id,
                equal_aspect,
                show_g_rings,
            } => {
                let Some(plot) = self.pane_scatter(pane_id) else {
                    return;
                };
                if plot.equal_aspect == equal_aspect && plot.show_g_rings == show_g_rings {
                    return;
                }
                self.record_undo();
                if let Some(plot) = self.pane_scatter_mut(pane_id) {
                    plot.equal_aspect = equal_aspect;
                    plot.show_g_rings = show_g_rings;
                }
                self.needs_repaint = true;
            }
            action::Action::SetGpsColor { pane_id, channel } => {
                let Some(plot) = self.pane_gps(pane_id) else {
                    return;
                };
                if plot.color == channel {
                    return;
                }
                self.record_undo();
                if let Some(plot) = self.pane_gps_mut(pane_id) {
                    plot.color = channel;
                }
                self.needs_repaint = true;
            }
            action::Action::SetGpsOptions {
                pane_id,
                outlier_radius,
                lod_window,
            } => {
                let Some(plot) = self.pane_gps(pane_id) else {
                    return;
                };
                if plot.outlier_radius == outlier_radius && plot.lod_window == lod_window {
                    return;
                }
                self.record_undo();
                if let Some(plot) = self.pane_gps_mut(pane_id) {
                    plot.outlier_radius = outlier_radius;
                    plot.lod_window = lod_window;
                }
                self.needs_repaint = true;
            }
            action::Action::AddPane(pane) => {
                self.record_undo();
                self.insert_pane(pane);
                self.needs_repaint = true;
            }
            action::Action::RemovePane(pane_id) => {
                if !matches!(
                    self.layout.tiles.get(pane_id),
                    Some(egui_tiles::Tile::Pane(_))
                ) {
                    return;
                }
                self.record_undo();
                self.layout.remove_recursively(pane_id);
                self.pane_states.remove(pane_id);
                self.needs_repaint = true;
            }
            action::Action::RetryFailedFetches => {
                self.clear_failed_loads();
                for source in mem::take(&mut self.catalog_errors).into_keys() {
                    effects.push(effect::Effect::RefreshCatalog(source));
                }
                self.needs_repaint = true;
            }
            action::Action::RequestShareLink => {
                effects.push(effect::Effect::CopyShareUrl);
            }
            action::Action::OpenOverlay(modal) => {
                self.overlay = Some(modal);
                self.needs_repaint = true;
            }
            action::Action::CloseOverlay => {
                if self.overlay.take().is_some() {
                    self.needs_repaint = true;
                }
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
                self.tile_states.remove(&key);
                self.query_engine.tile_cache.insert(key, series);
            }
            effect::HostEvent::TileFailed { key, error } => {
                self.tile_states.insert(key, LoadState::Failed(error));
            }
            effect::HostEvent::CatalogLoaded { source, snapshot } => {
                self.catalog_errors.remove(&source);
                match source {
                    effect::CatalogSource::Local => self.local_catalog = snapshot,
                    effect::CatalogSource::Remote => self.remote_catalog = Some(snapshot),
                }
                self.clear_failed_loads();
                self.sync_query_engine_assets();
                if self.timeline_needs_fit {
                    self.fit_timeline_to_active_day();
                }
            }
            effect::HostEvent::CatalogFailed { source, error } => {
                self.catalog_errors.insert(source, error);
            }
            effect::HostEvent::SuperDbcLoaded { sha256, database } => {
                self.superdbc_states.remove(&sha256);
                self.query_engine.superdbcs.insert(sha256, *database);
            }
            effect::HostEvent::SuperDbcFailed { sha256, error } => {
                self.superdbc_states
                    .insert(sha256, LoadState::Failed(error));
            }
        }
        self.needs_repaint = true;
    }

    fn load_error_count(&self) -> usize {
        let tile_failures = self
            .tile_states
            .values()
            .filter(|state| state.error().is_some())
            .count();
        let superdbc_failures = self
            .superdbc_states
            .values()
            .filter(|state| state.error().is_some())
            .count();
        self.catalog_errors.len() + superdbc_failures + tile_failures
    }

    fn load_errors(&self) -> Vec<ui::overlay::LoadErrorEntry> {
        let mut entries = Vec::new();

        for (source, error) in &self.catalog_errors {
            let label = match source {
                effect::CatalogSource::Local => "Catalog (Local)",
                effect::CatalogSource::Remote => "Catalog (Remote)",
            };
            entries.push(ui::overlay::LoadErrorEntry {
                label: label.to_owned(),
                error: error.clone(),
            });
        }

        for (hash, state) in &self.superdbc_states {
            if let Some(error) = state.error() {
                let short_hash = &hash[..hash.floor_char_boundary(SUPERDBC_HASH_PREVIEW_LEN)];
                entries.push(ui::overlay::LoadErrorEntry {
                    label: format!("SuperDBC {short_hash}"),
                    error: error.to_owned(),
                });
            }
        }

        let mut tile_errors: Vec<(&daqcore::query::tile::TileKey, &str)> = self
            .tile_states
            .iter()
            .filter_map(|(key, state)| Some((key, state.error()?)))
            .collect();
        tile_errors.sort_by(|(a, _), (b, _)| {
            a.partition_id
                .cmp(&b.partition_id)
                .then_with(|| a.signal_key.cmp(&b.signal_key))
                .then_with(|| a.lod.as_str().cmp(b.lod.as_str()))
        });
        for (key, error) in tile_errors {
            entries.push(ui::overlay::LoadErrorEntry {
                label: format!(
                    "Tile {} · {} ({})",
                    key.partition_id,
                    key.signal_key,
                    key.lod.as_str()
                ),
                error: error.to_owned(),
            });
        }

        entries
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
        enqueue_missing_tiles(&result.missing_tiles, &mut self.tile_states, effects);
        result
    }

    /// Render the viewer layout.
    /// Trigger repaints only when requested demands.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        custom_host: &mut dyn host::CustomPaneHost,
        effects: &mut Vec<effect::Effect>,
    ) {
        let ctx = ui.ctx().clone();
        // Use zoom_factor rather than pixels_per_point to preserve native HiDPI and browser DPR.
        ctx.set_zoom_factor(self.zoom_factor);
        self.theme.apply(&ctx);
        let load_error_count = self.load_error_count();
        if matches!(self.overlay, Some(ui::overlay::Modal::LoadErrors)) && load_error_count == 0 {
            self.overlay = None;
        }
        ui::overlay::set_active(&ctx, self.overlay.is_some());
        self.advance_playback(&ctx);

        let mut pending_actions = Vec::new();
        self.show_top_bar(
            ui,
            custom_host.custom_panes(),
            load_error_count,
            &mut pending_actions,
        );

        let partitions = self.active_partition_summaries();
        self.timeline_bar.show(
            ui,
            &self.timeline,
            self.theme,
            &partitions,
            &mut pending_actions,
        );

        let partition_descriptors: Vec<_> =
            partitions.into_iter().map(|part| part.descriptor).collect();
        self.enqueue_missing_superdbcs(&partition_descriptors, effects);

        self.show_central_panel(
            ui,
            custom_host,
            &partition_descriptors,
            effects,
            &mut pending_actions,
        );
        self.show_overlay(&ctx, &mut pending_actions);

        for action in pending_actions {
            self.apply(action, effects);
        }

        if self.take_repaint_request() {
            ctx.request_repaint();
        }
    }

    fn show_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        custom_panes: &[&str],
        load_error_count: usize,
        pending_actions: &mut Vec<action::Action>,
    ) {
        let input = ui::top_bar::TopBarInput {
            active_day: self.active_day.as_deref(),
            local_catalog: &self.local_catalog,
            remote_catalog: self.remote_catalog.as_ref(),
            playhead_confidence: self.clock_confidence_at(self.timeline.playhead_utc_ms),
            custom_panes,
            load_error_count,
            theme: self.theme,
            zoom_factor: self.zoom_factor,
            can_undo: self.undo.can_undo(),
            can_redo: self.undo.can_redo(),
        };
        self.top_bar.show(ui, input, pending_actions);
    }

    fn show_central_panel(
        &mut self,
        ui: &mut egui::Ui,
        custom_host: &mut dyn host::CustomPaneHost,
        partitions: &[daqcore::query::PartitionDescriptor],
        effects: &mut Vec<effect::Effect>,
        pending_actions: &mut Vec<action::Action>,
    ) {
        egui::CentralPanel::default().show(ui, |ui| {
            if self.layout.is_empty() {
                show_empty_state(ui, custom_host.custom_panes(), pending_actions);
            } else {
                let mut behavior = pane::ViewerTileBehavior {
                    custom_host,
                    pane_states: &mut self.pane_states,
                    ctx: pane::PaneContext {
                        timeline: &self.timeline,
                        theme: self.theme,
                        partitions,
                        query_engine: &mut self.query_engine,
                        tile_states: &mut self.tile_states,
                        effects,
                        pending_actions,
                    },
                };
                self.layout.ui(&mut behavior, ui);
            }
        });
    }

    fn show_overlay(&self, ctx: &egui::Context, pending_actions: &mut Vec<action::Action>) {
        let load_errors = matches!(self.overlay, Some(ui::overlay::Modal::LoadErrors))
            .then(|| self.load_errors());
        if let Some(modal) = &self.overlay
            && modal.show(ctx, load_errors.as_deref().unwrap_or(&[]), pending_actions)
        {
            pending_actions.push(action::Action::CloseOverlay);
        }
    }

    fn advance_playback(&mut self, ctx: &egui::Context) {
        if !self.timeline.playing || self.timeline.end_utc_ms <= self.timeline.start_utc_ms {
            return;
        }
        let dt_secs = ctx
            .input(|input| input.stable_dt)
            .clamp(0.0, MAX_PLAYBACK_DT_SECS);
        let delta_ms =
            (f64::from(dt_secs) * 1_000.0 * f64::from(self.timeline.playback_rate)).round() as i64;
        if delta_ms <= 0 {
            return;
        }
        let next = self.timeline.playhead_utc_ms.saturating_add(delta_ms);
        if next >= self.timeline.end_utc_ms {
            self.timeline.playhead_utc_ms = self.timeline.end_utc_ms;
            self.timeline.playing = false;
        } else {
            self.timeline.playhead_utc_ms = next;
        }
        self.needs_repaint = true;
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
        if self.active_day != snapshot.active_day {
            self.clear_failed_loads();
        }
        self.active_day = snapshot.active_day;
        self.timeline
            .set_range(snapshot.start_utc_ms, snapshot.end_utc_ms);
        self.timeline_needs_fit = false;
        self.layout = snapshot.layout;
        self.pane_states.retain_tiles(&self.layout.tiles);
    }

    fn insert_pane(&mut self, mut pane: pane::Pane) {
        if let pane::Pane::Custom { kind, id } = &mut pane
            && id.is_empty()
        {
            *id = format!("{kind}-{}", self.next_custom_pane_id);
            self.next_custom_pane_id = self.next_custom_pane_id.saturating_add(1);
        }
        let tile_id = self.layout.tiles.insert_pane(pane);
        match self.layout.root {
            None => self.layout.root = Some(tile_id),
            Some(root_id) => match self.layout.tiles.get_mut(root_id) {
                Some(egui_tiles::Tile::Container(egui_tiles::Container::Linear(linear))) => {
                    linear.children.push(tile_id);
                }
                // Single panes are wrapped in Container::Tabs after simplification because
                // all_panes_must_have_tabs is enabled, so split vertically instead of hiding
                // the existing pane behind a new tab.
                Some(_) => {
                    let container_id = self
                        .layout
                        .tiles
                        .insert_vertical_tile(vec![root_id, tile_id]);
                    self.layout.root = Some(container_id);
                }
                None => self.layout.root = Some(tile_id),
            },
        }
        self.layout.make_active(|id, _| id == tile_id);
    }

    fn record_undo(&mut self) {
        let snapshot = self.snapshot();
        self.undo.record(snapshot);
    }

    fn pane_traces(&self, pane_id: egui_tiles::TileId) -> Option<&[action::ChannelSpec]> {
        match self.layout.tiles.get(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::LinePlot { traces }) => Some(traces),
            egui_tiles::Tile::Pane(pane::Pane::StateLane { channels }) => Some(channels),
            _ => None,
        }
    }

    fn pane_traces_mut(
        &mut self,
        pane_id: egui_tiles::TileId,
    ) -> Option<&mut Vec<action::ChannelSpec>> {
        match self.layout.tiles.get_mut(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::LinePlot { traces }) => Some(traces),
            egui_tiles::Tile::Pane(pane::Pane::StateLane { channels }) => Some(channels),
            _ => None,
        }
    }

    fn pane_scatter(
        &self,
        pane_id: egui_tiles::TileId,
    ) -> Option<&panes::scatter_plot::ScatterPlot> {
        match self.layout.tiles.get(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::ScatterPlot(plot)) => Some(plot),
            _ => None,
        }
    }

    fn pane_scatter_mut(
        &mut self,
        pane_id: egui_tiles::TileId,
    ) -> Option<&mut panes::scatter_plot::ScatterPlot> {
        match self.layout.tiles.get_mut(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::ScatterPlot(plot)) => Some(plot),
            _ => None,
        }
    }

    fn pane_gps(&self, pane_id: egui_tiles::TileId) -> Option<&panes::gps_plot::GpsPlot> {
        match self.layout.tiles.get(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::GpsPlot(plot)) => Some(plot),
            _ => None,
        }
    }

    fn pane_gps_mut(
        &mut self,
        pane_id: egui_tiles::TileId,
    ) -> Option<&mut panes::gps_plot::GpsPlot> {
        match self.layout.tiles.get_mut(pane_id)? {
            egui_tiles::Tile::Pane(pane::Pane::GpsPlot(plot)) => Some(plot),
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

    fn enqueue_missing_superdbcs(
        &mut self,
        partitions: &[daqcore::query::PartitionDescriptor],
        effects: &mut Vec<effect::Effect>,
    ) {
        for part in partitions {
            let hash = part.superdbc_hash.as_str();
            if hash.is_empty()
                || self.query_engine.superdbcs.contains_key(hash)
                || self.superdbc_states.contains_key(hash)
            {
                continue;
            }
            let owned = hash.to_owned();
            self.superdbc_states
                .insert(owned.clone(), LoadState::InFlight);
            effects.push(effect::Effect::FetchSuperDbc(owned));
        }
    }

    fn clear_failed_loads(&mut self) {
        self.tile_states.retain(|_, state| state.error().is_none());
        self.superdbc_states
            .retain(|_, state| state.error().is_none());
    }
}

pub fn enqueue_missing_tiles(
    missing: &[daqcore::query::tile::TileKey],
    tile_states: &mut HashMap<daqcore::query::tile::TileKey, LoadState>,
    effects: &mut Vec<effect::Effect>,
) {
    for key in missing {
        if !tile_states.contains_key(key) {
            tile_states.insert(key.clone(), LoadState::InFlight);
            effects.push(effect::Effect::FetchTile(key.clone()));
        }
    }
}

fn show_empty_state(
    ui: &mut egui::Ui,
    custom_panes: &[&str],
    pending_actions: &mut Vec<action::Action>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.heading("DAQ Viewer");
        ui.label("Open a pane to start plotting.");
        ui.add_space(8.0);
        let button_size = egui::vec2(EMPTY_STATE_BUTTON_WIDTH, 0.0);
        for pane in action::Action::builtin_panes() {
            if ui
                .add(egui::Button::new(format!("+ {}", pane.title())).min_size(button_size))
                .clicked()
            {
                pending_actions.push(action::Action::AddPane(pane));
            }
        }
        for &kind in custom_panes {
            if ui
                .add(egui::Button::new(format!("+ {kind}")).min_size(button_size))
                .clicked()
            {
                pending_actions.push(action::Action::AddPane(pane::Pane::Custom {
                    kind: kind.to_owned(),
                    id: String::new(),
                }));
            }
        }
    });
}
