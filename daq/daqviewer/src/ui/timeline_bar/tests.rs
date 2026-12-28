use crate::{action, effect, host, model, ui};
use std::num;

const SCREEN_SIZE: egui::Vec2 = egui::vec2(800.0, 600.0);
// Track lane sits at the top of the bottom timeline panel.
const TRACK_Y: f32 = SCREEN_SIZE.y - ui::timeline_bar::TIMELINE_PANEL_HEIGHT
    + ui::timeline_bar::TRACK_LANE_HEIGHT * 0.5;

fn viewer_with_day(day_start: i64, day_end: i64, vp_start: i64, vp_end: i64) -> model::ViewerModel {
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

fn run_frame(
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

fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn drag_emits_single_undo_checkpoint_and_click_scrubs_playhead() {
    let mut viewer = viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    viewer.apply(action::Action::SetPlayhead(30_000), &mut effects);
    let ctx = egui::Context::default();

    // Frame 0: lay out the timeline bar.
    run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Drag inside the [20s, 60s] viewport window across 5 frames to pan right.
    let start_pos = egui::pos2(320.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(start_pos),
            pointer_button(start_pos, true),
        ],
        0.02,
    );
    for step in 1..=5 {
        let pos = egui::pos2(320.0 + (step as f32) * 20.0, TRACK_Y);
        run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(pos)],
            0.02 + (step as f64) * 0.02,
        );
        // Domain viewport must not mutate until pointer release.
        assert_eq!(viewer.timeline.start_utc_ms, 20_000);
        assert_eq!(viewer.timeline.end_utc_ms, 60_000);
    }

    let end_pos = egui::pos2(420.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![pointer_button(end_pos, false)],
        0.20,
    );
    assert!(
        viewer.timeline.start_utc_ms > 25_000,
        "releasing pan drag should commit shifted viewport (got {}..{})",
        viewer.timeline.start_utc_ms,
        viewer.timeline.end_utc_ms,
    );
    assert_eq!(
        viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms,
        40_000,
        "panning should preserve viewport span"
    );

    // A single Undo must revert the entire multi-frame drag.
    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(viewer.timeline.start_utc_ms, 20_000);
    assert_eq!(viewer.timeline.end_utc_ms, 60_000);

    // Plain click (no drag) inside the viewport window should scrub playhead without polluting Undo.
    let click_pos = egui::pos2(400.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(click_pos),
            pointer_button(click_pos, true),
        ],
        0.30,
    );
    run_frame(
        &ctx,
        &mut viewer,
        vec![pointer_button(click_pos, false)],
        0.32,
    );
    assert!(
        (viewer.timeline.playhead_utc_ms - 50_000).abs() < 3_000,
        "plain click inside viewport should scrub playhead near 50s (got {})",
        viewer.timeline.playhead_utc_ms,
    );
    assert_eq!(
        viewer.timeline.start_utc_ms, 20_000,
        "plain click should not change viewport"
    );
}

#[test]
fn overlay_cancels_active_drag_and_blocks_wheel_zoom() {
    let mut viewer = viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    let ctx = egui::Context::default();

    run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Start dragging the viewport window right.
    let start_pos = egui::pos2(320.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(start_pos),
            pointer_button(start_pos, true),
        ],
        0.02,
    );
    let mid_pos = egui::pos2(420.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(mid_pos)],
        0.04,
    );

    // Open a modal mid-drag, then release pointer and scroll the mouse wheel.
    viewer.apply(
        action::Action::OpenOverlay(ui::overlay::Modal::Notice {
            title: "Busy".to_owned(),
            body: "Modal open".to_owned(),
        }),
        &mut effects,
    );
    run_frame(
        &ctx,
        &mut viewer,
        vec![pointer_button(mid_pos, false)],
        0.06,
    );
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(mid_pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 4.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
        0.08,
    );

    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (20_000, 60_000),
        "opening an overlay mid-drag must cancel the drag and block wheel zoom"
    );
}

#[test]
fn wheel_zoom_anchors_cursor_and_respects_bounds() {
    let mut viewer = viewer_with_day(0, 100_000, 0, 100_000);
    let ctx = egui::Context::default();

    run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Hover at 40% across the 800pt bar (~40s) and zoom in repeatedly.
    let hover_pos = egui::pos2(320.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(hover_pos)],
        0.02,
    );

    for step in 1..=25 {
        run_frame(
            &ctx,
            &mut viewer,
            vec![
                egui::Event::PointerMoved(hover_pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, 2.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            0.02 + (step as f64) * 0.02,
        );
    }

    let zoomed_span = viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms;
    assert!(
        zoomed_span >= ui::timeline_bar::MIN_VIEWPORT_SPAN_MS,
        "wheel zoom must never shrink below MIN_VIEWPORT_SPAN_MS (got {zoomed_span})"
    );
    assert!(
        zoomed_span < 10_000,
        "repeated wheel zoom-in should narrow viewport (got {zoomed_span})"
    );
    assert!(
        viewer.timeline.start_utc_ms <= 42_000 && viewer.timeline.end_utc_ms >= 38_000,
        "zooming around 40% cursor should keep ~40s inside viewport (got {}..{})",
        viewer.timeline.start_utc_ms,
        viewer.timeline.end_utc_ms,
    );

    // Zoom back out repeatedly — must never escape day bounds [0, 100_000].
    for step in 1..=30 {
        run_frame(
            &ctx,
            &mut viewer,
            vec![
                egui::Event::PointerMoved(hover_pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -2.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            0.60 + (step as f64) * 0.02,
        );
    }

    assert_eq!(viewer.timeline.start_utc_ms, 0);
    assert_eq!(viewer.timeline.end_utc_ms, 100_000);
}

#[test]
fn click_and_scrub_outside_viewport_moves_playhead_to_pointer() {
    let mut viewer = viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    viewer.apply(action::Action::SetPlayhead(30_000), &mut effects);
    let ctx = egui::Context::default();

    run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Click at 80% across the 800pt bar (~80s), outside the [20s, 60s] viewport.
    let outside_pos = egui::pos2(640.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(outside_pos),
            pointer_button(outside_pos, true),
        ],
        0.02,
    );
    run_frame(
        &ctx,
        &mut viewer,
        vec![pointer_button(outside_pos, false)],
        0.04,
    );

    assert!(
        (viewer.timeline.playhead_utc_ms - 80_000).abs() < 4_000,
        "clicking outside viewport [20s, 60s] at ~80s should move playhead near 80s (got {})",
        viewer.timeline.playhead_utc_ms,
    );
}

#[test]
fn single_wheel_tick_zooms_once_and_does_not_flood_undo() {
    let mut viewer = viewer_with_day(0, 100_000, 0, 100_000);
    viewer.undo.clear();
    let mut effects = Vec::new();
    let ctx = egui::Context::default();

    let hover_pos = egui::pos2(400.0, TRACK_Y);
    run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(hover_pos)],
        0.0,
    );

    // Zooming out while already at full day bounds must not record a no-op undo entry.
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(hover_pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, -2.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
        0.02,
    );
    for step in 1..=3 {
        run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(hover_pos)],
            0.02 + (step as f64) * 0.016,
        );
    }
    assert!(
        !viewer.undo.can_undo(),
        "no-op zoom out at full day bounds must not push an undo checkpoint"
    );

    // A single zoom-in wheel tick followed by 5 idle frames should zoom once (~0.8x) and need 1 Undo.
    run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(hover_pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 2.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
        0.20,
    );
    for step in 1..=5 {
        run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(hover_pos)],
            0.20 + (step as f64) * 0.016,
        );
    }

    let span = viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms;
    assert!(
        (70_000..=90_000).contains(&span),
        "a single wheel tick should zoom roughly once (~80s), not compound across decay frames (got {span}ms)"
    );

    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (0, 100_000),
        "a single Undo should revert a single wheel tick"
    );
}
