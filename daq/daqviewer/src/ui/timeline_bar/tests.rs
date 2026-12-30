use crate::{action, model, test_support, ui};

// Track lane sits at the top of the bottom timeline panel.
const TRACK_Y: f32 = test_support::SCREEN_SIZE.y - ui::timeline_bar::TIMELINE_PANEL_HEIGHT
    + ui::timeline_bar::TRACK_LANE_HEIGHT * 0.5;

fn primary_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    test_support::pointer_button(pos, egui::PointerButton::Primary, pressed)
}

fn click_track(ctx: &egui::Context, viewer: &mut model::ViewerModel, x: f32, time: f64) {
    let pos = egui::pos2(x, TRACK_Y);
    test_support::run_frame(
        ctx,
        viewer,
        vec![egui::Event::PointerMoved(pos), primary_button(pos, true)],
        time,
    );
    test_support::run_frame(ctx, viewer, vec![primary_button(pos, false)], time + 0.02);
}

#[test]
fn drag_emits_single_undo_checkpoint_and_click_scrubs_playhead() {
    let mut viewer = test_support::viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    viewer.apply(action::Action::SetPlayhead(30_000), &mut effects);
    let ctx = egui::Context::default();

    test_support::run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Drag inside the [20s, 60s] viewport across 5 frames to pan right.
    let start_pos = egui::pos2(320.0, TRACK_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(start_pos),
            primary_button(start_pos, true),
        ],
        0.02,
    );
    for step in 1..=5 {
        let pos = egui::pos2(320.0 + (step as f32) * 20.0, TRACK_Y);
        test_support::run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(pos)],
            0.02 + (step as f64) * 0.02,
        );
        assert_eq!(
            (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
            (20_000, 60_000)
        );
    }

    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![primary_button(egui::pos2(420.0, TRACK_Y), false)],
        0.20,
    );
    assert!(viewer.timeline.start_utc_ms > 25_000);
    assert_eq!(
        viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms,
        40_000
    );

    // A single Undo must revert the entire multi-frame drag.
    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (20_000, 60_000)
    );

    // Plain click inside the viewport scrubs the playhead without shifting the viewport.
    click_track(&ctx, &mut viewer, 400.0, 0.30);
    assert!((viewer.timeline.playhead_utc_ms - 50_000).abs() < 3_000);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (20_000, 60_000)
    );
}

#[test]
fn scrub_outside_viewport_recenters_and_inside_drag_preserves_viewport() {
    let mut viewer = test_support::viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    viewer.apply(action::Action::SetPlayhead(30_000), &mut effects);
    let ctx = egui::Context::default();

    test_support::run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Click at ~80s (outside [20s, 60s]) — playhead must reach ~80s.
    click_track(&ctx, &mut viewer, 640.0, 0.02);
    assert!(
        (viewer.timeline.playhead_utc_ms - 80_000).abs() < 4_000,
        "clicking outside viewport at ~80s should move playhead near 80s (got {})",
        viewer.timeline.playhead_utc_ms,
    );

    // Reset to [20s, 60s], start a scrub drag outside at ~12.5s, and drag back inside to ~45s.
    // Because the pointer is back inside the initial viewport, releasing must not recenter it.
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: 20_000,
            end_utc_ms: 60_000,
        },
        &mut effects,
    );
    test_support::run_frame(&ctx, &mut viewer, Vec::new(), 0.10);

    let outside_start = egui::pos2(100.0, TRACK_Y);
    let outside_drag = egui::pos2(115.0, TRACK_Y);
    let inside_pos = egui::pos2(360.0, TRACK_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(outside_start),
            primary_button(outside_start, true),
        ],
        0.12,
    );
    // Move slightly while still outside [20s, 60s] so egui begins a ScrubPlayhead drag.
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(outside_drag)],
        0.14,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(inside_pos)],
        0.16,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![primary_button(inside_pos, false)],
        0.18,
    );

    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (20_000, 60_000),
        "scrubbing back inside the initial viewport must not recenter it"
    );
}

#[test]
fn overlay_cancels_active_drag_and_blocks_wheel_zoom() {
    let mut viewer = test_support::viewer_with_day(0, 100_000, 20_000, 60_000);
    let mut effects = Vec::new();
    let ctx = egui::Context::default();

    test_support::run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    let start_pos = egui::pos2(320.0, TRACK_Y);
    let mid_pos = egui::pos2(420.0, TRACK_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(start_pos),
            primary_button(start_pos, true),
        ],
        0.02,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(mid_pos)],
        0.04,
    );

    // Open a modal mid-drag, then release pointer and scroll wheel.
    viewer.apply(
        action::Action::OpenOverlay(ui::overlay::Modal::Notice {
            title: "Busy".to_owned(),
            body: "Modal open".to_owned(),
        }),
        &mut effects,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![primary_button(mid_pos, false)],
        0.06,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        test_support::wheel_events(mid_pos, 4.0),
        0.08,
    );

    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (20_000, 60_000),
        "opening an overlay mid-drag must cancel the drag and block wheel zoom"
    );
}

#[test]
fn wheel_zoom_respects_single_tick_undo_anchoring_and_bounds() {
    let mut viewer = test_support::viewer_with_day(0, 100_000, 0, 100_000);
    viewer.undo.clear();
    let mut effects = Vec::new();
    let ctx = egui::Context::default();

    let hover_pos = egui::pos2(320.0, TRACK_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(hover_pos)],
        0.0,
    );

    // No-op zoom out at full day bounds must not record an undo entry.
    test_support::run_frame(
        &ctx,
        &mut viewer,
        test_support::wheel_events(hover_pos, -2.0),
        0.02,
    );
    for step in 1..=3 {
        test_support::run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(hover_pos)],
            0.02 + (step as f64) * 0.016,
        );
    }
    assert!(!viewer.undo.can_undo(), "no-op zoom out must not push undo");

    // A single wheel tick followed by 5 idle frames should zoom once and need 1 Undo.
    test_support::run_frame(
        &ctx,
        &mut viewer,
        test_support::wheel_events(hover_pos, 2.0),
        0.20,
    );
    for step in 1..=5 {
        test_support::run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(hover_pos)],
            0.20 + (step as f64) * 0.016,
        );
    }
    let single_span = viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms;
    assert!(
        (70_000..=90_000).contains(&single_span),
        "single wheel tick should zoom once (~80s), not compound across frames (got {single_span}ms)"
    );
    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (0, 100_000)
    );

    // Repeated zoom-in around 40% (~40s) must narrow, stay anchored, and respect MIN_VIEWPORT_SPAN_MS.
    for step in 1..=25 {
        test_support::run_frame(
            &ctx,
            &mut viewer,
            test_support::wheel_events(hover_pos, 2.0),
            0.40 + (step as f64) * 0.02,
        );
    }
    let zoomed_span = viewer.timeline.end_utc_ms - viewer.timeline.start_utc_ms;
    assert!(zoomed_span >= ui::timeline_bar::MIN_VIEWPORT_SPAN_MS);
    assert!(zoomed_span < 10_000);
    assert!(viewer.timeline.start_utc_ms <= 40_000 && viewer.timeline.end_utc_ms >= 40_000);

    // Repeated zoom-out must stop cleanly at day bounds [0, 100_000].
    for step in 1..=30 {
        test_support::run_frame(
            &ctx,
            &mut viewer,
            test_support::wheel_events(hover_pos, -2.0),
            1.0 + (step as f64) * 0.02,
        );
    }
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (0, 100_000)
    );
}
