use crate::{action, test_support, ui};

const TRACK_Y: f32 = test_support::SCREEN_SIZE.y - ui::timeline_bar::TIMELINE_PANEL_HEIGHT
    + ui::timeline_bar::TRACK_LANE_HEIGHT * 0.5;

fn track(x: f32) -> egui::Pos2 {
    egui::pos2(x, TRACK_Y)
}

#[test]
fn drag_emits_single_undo_checkpoint_and_click_scrubs_playhead() {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 20_000, 60_000);
    app.apply(action::Action::SetPlayhead(30_000));
    app.step(Vec::new());

    app.press(egui::PointerButton::Primary, track(320.0));
    for step in 1..=5 {
        app.move_to(track(320.0 + (step as f32) * 20.0));
        assert_eq!(app.viewport(), (20_000, 60_000));
    }
    app.release(egui::PointerButton::Primary, track(420.0));

    let (start, end) = app.viewport();
    assert!(start > 25_000);
    assert_eq!(end - start, 40_000);

    app.apply(action::Action::Undo);
    assert_eq!(app.viewport(), (20_000, 60_000));

    app.click(track(400.0));
    assert!((app.viewer.timeline.playhead_utc_ms - 50_000).abs() < 3_000);
    assert_eq!(app.viewport(), (20_000, 60_000));
}

#[test]
fn scrub_outside_viewport_recenters_and_inside_drag_preserves_viewport() {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 20_000, 60_000);
    app.apply(action::Action::SetPlayhead(30_000));
    app.step(Vec::new());

    app.click(track(640.0));
    assert!(
        (app.viewer.timeline.playhead_utc_ms - 80_000).abs() < 4_000,
        "clicking outside viewport at ~80s should move playhead near 80s (got {})",
        app.viewer.timeline.playhead_utc_ms,
    );

    app.apply(action::Action::SetViewport {
        start_utc_ms: 20_000,
        end_utc_ms: 60_000,
    });
    app.step(Vec::new());

    // Begin a scrub drag outside [20s, 60s], then release back inside it.
    app.press(egui::PointerButton::Primary, track(100.0));
    app.move_to(track(115.0));
    app.move_to(track(360.0));
    app.release(egui::PointerButton::Primary, track(360.0));

    assert_eq!(
        app.viewport(),
        (20_000, 60_000),
        "scrubbing back inside the initial viewport must not recenter it"
    );
}

#[test]
fn overlay_cancels_active_drag_and_blocks_wheel_zoom() {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 20_000, 60_000);
    app.step(Vec::new());

    app.press(egui::PointerButton::Primary, track(320.0));
    app.move_to(track(420.0));
    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::Notice {
        title: "Busy".to_owned(),
        body: "Modal open".to_owned(),
    }));
    app.release(egui::PointerButton::Primary, track(420.0));
    app.wheel(track(420.0), 4.0);

    assert_eq!(
        app.viewport(),
        (20_000, 60_000),
        "opening an overlay mid-drag must cancel the drag and block wheel zoom"
    );
}

#[test]
fn wheel_zoom_respects_single_tick_undo_anchoring_and_bounds() {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 0, 100_000);
    app.viewer.undo.clear();

    let hover = track(320.0);
    app.move_to(hover);

    app.wheel(hover, -2.0);
    for _ in 0..3 {
        app.move_to(hover);
    }
    assert!(
        !app.viewer.undo.can_undo(),
        "no-op zoom out must not push undo"
    );

    app.wheel(hover, 2.0);
    for _ in 0..5 {
        app.move_to(hover);
    }
    let single_span = app.viewport().1 - app.viewport().0;
    assert!(
        (70_000..=90_000).contains(&single_span),
        "single wheel tick should zoom once (~80s), not compound across frames (got {single_span}ms)"
    );
    app.apply(action::Action::Undo);
    assert_eq!(app.viewport(), (0, 100_000));

    for _ in 0..25 {
        app.wheel(hover, 2.0);
    }
    let (start, end) = app.viewport();
    assert!(end - start >= ui::timeline_bar::MIN_VIEWPORT_SPAN_MS);
    assert!(end - start < 10_000);
    assert!(start <= 40_000 && end >= 40_000);

    for _ in 0..30 {
        app.wheel(hover, -2.0);
    }
    assert_eq!(app.viewport(), (0, 100_000));
}
