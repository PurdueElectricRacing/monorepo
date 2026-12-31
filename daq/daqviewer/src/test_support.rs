use crate::{action, effect, host, model, pane, panes};
use std::num;

pub const SCREEN_SIZE: egui::Vec2 = egui::vec2(800.0, 600.0);
const FRAME_DT_SECS: f64 = 0.02;

pub struct TestViewer {
    pub ctx: egui::Context,
    pub viewer: model::ViewerModel,
    time: f64,
}

impl TestViewer {
    pub fn empty() -> Self {
        Self {
            ctx: egui::Context::default(),
            viewer: model::ViewerModel::new(
                num::NonZeroUsize::new(16).expect("non-zero"),
                num::NonZeroUsize::new(16).expect("non-zero"),
            ),
            time: 0.0,
        }
    }

    pub fn with_day(day_start: i64, day_end: i64, vp_start: i64, vp_end: i64) -> Self {
        let mut harness = Self::empty();
        harness
            .viewer
            .on_host_event(effect::HostEvent::CatalogLoaded {
                source: effect::CatalogSource::Local,
                snapshot: daqcore::catalog::CatalogSnapshot {
                    partitions: vec![daqcore::catalog::PartitionSummary {
                        day_id: "day-1".to_owned(),
                        descriptor: daqcore::query::PartitionDescriptor {
                            partition_id: "p1".to_owned(),
                            asset_id: "per27".to_owned(),
                            superdbc_hash: "a".repeat(64),
                            start_utc_ms: day_start,
                            end_utc_ms: day_end,
                        },
                        clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
                    }],
                    ..Default::default()
                },
            });
        harness.apply(action::Action::SelectDay("day-1".to_owned()));
        harness.apply(action::Action::SetViewport {
            start_utc_ms: vp_start,
            end_utc_ms: vp_end,
        });
        harness
    }

    pub fn with_line_plot(day_start: i64, day_end: i64, vp_start: i64, vp_end: i64) -> Self {
        let mut harness = Self::with_day(day_start, day_end, vp_start, vp_end);
        let mut tiles = egui_tiles::Tiles::default();
        let plot_id = tiles.insert_pane(pane::Pane::LinePlot {
            traces: vec![action::ChannelSpec::raw("Motor.Rpm")],
        });
        harness.viewer.layout =
            egui_tiles::Tree::new(egui::Id::unique("line_plot_test_layout"), plot_id, tiles);
        harness
    }

    pub fn with_scatter_plot(
        day_start: i64,
        day_end: i64,
        vp_start: i64,
        vp_end: i64,
        config: panes::scatter_plot::ScatterPlot,
    ) -> (Self, egui_tiles::TileId) {
        let mut harness = Self::with_day(day_start, day_end, vp_start, vp_end);
        let mut tiles = egui_tiles::Tiles::default();
        let plot_id = tiles.insert_pane(pane::Pane::ScatterPlot(config));
        harness.viewer.layout =
            egui_tiles::Tree::new(egui::Id::unique("scatter_plot_test_layout"), plot_id, tiles);
        (harness, plot_id)
    }

    pub fn load_raw_tile(&mut self, signal: &str, samples: Vec<daqcore::series::RawSample>) {
        self.viewer.on_host_event(effect::HostEvent::TileLoaded {
            key: daqcore::query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: signal.to_owned(),
                lod: daqcore::series::LodTier::FullRes,
            },
            series: daqcore::series::SignalSeries::Raw(samples),
        });
    }

    pub fn apply(&mut self, action: action::Action) {
        let mut effects = Vec::new();
        self.viewer.apply(action, &mut effects);
    }

    pub fn viewport(&self) -> (i64, i64) {
        (
            self.viewer.timeline.start_utc_ms,
            self.viewer.timeline.end_utc_ms,
        )
    }

    pub fn step_at(&mut self, time: f64, events: Vec<egui::Event>) {
        self.time = time;
        let mut custom_host = host::NoopPaneHost;
        let mut effects = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN_SIZE)),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            self.viewer.show(ui, &mut custom_host, &mut effects);
        });
        output.textures_delta.clear();
    }

    pub fn step(&mut self, events: Vec<egui::Event>) {
        let next = self.time + FRAME_DT_SECS;
        self.step_at(next, events);
    }

    pub fn press(&mut self, button: egui::PointerButton, pos: egui::Pos2) {
        self.step(vec![
            egui::Event::PointerMoved(pos),
            pointer_button(pos, button, true),
        ]);
    }

    pub fn move_to(&mut self, pos: egui::Pos2) {
        self.step(vec![egui::Event::PointerMoved(pos)]);
    }

    pub fn release(&mut self, button: egui::PointerButton, pos: egui::Pos2) {
        self.step(vec![pointer_button(pos, button, false)]);
    }

    pub fn click(&mut self, pos: egui::Pos2) {
        self.press(egui::PointerButton::Primary, pos);
        self.release(egui::PointerButton::Primary, pos);
    }

    pub fn double_click(&mut self, pos: egui::Pos2) {
        self.click(pos);
        self.click(pos);
    }

    pub fn drag(
        &mut self,
        button: egui::PointerButton,
        from: egui::Pos2,
        to: egui::Pos2,
        steps: usize,
    ) {
        self.press(button, from);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.move_to(from.lerp(to, t));
        }
        self.release(button, to);
    }

    pub fn wheel(&mut self, pos: egui::Pos2, dy: f32) {
        self.step(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
}

fn pointer_button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
