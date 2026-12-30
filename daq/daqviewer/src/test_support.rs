use crate::{action, effect, host, model};
use std::num;

pub const SCREEN_SIZE: egui::Vec2 = egui::vec2(800.0, 600.0);

pub fn viewer_with_day(
    day_start: i64,
    day_end: i64,
    vp_start: i64,
    vp_end: i64,
) -> model::ViewerModel {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    viewer.on_host_event(effect::HostEvent::CatalogLoaded {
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
    let mut effects = Vec::new();
    viewer.apply(action::Action::SelectDay("day-1".to_owned()), &mut effects);
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: vp_start,
            end_utc_ms: vp_end,
        },
        &mut effects,
    );
    viewer
}

pub fn run_frame(
    ctx: &egui::Context,
    viewer: &mut model::ViewerModel,
    events: Vec<egui::Event>,
    time: f64,
) {
    let mut custom_host = host::NoopPaneHost;
    let mut effects = Vec::new();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN_SIZE)),
        time: Some(time),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
}

pub fn pointer_button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

pub fn wheel_events(pos: egui::Pos2, dy: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, dy),
            modifiers: egui::Modifiers::NONE,
        },
    ]
}
