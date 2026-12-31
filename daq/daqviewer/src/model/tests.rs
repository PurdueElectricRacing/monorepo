use crate::{action, pane, panes, test_support};

#[test]
fn play_at_end_of_viewport_does_not_immediately_repause() {
    let mut app = test_support::TestViewer::empty();
    app.apply(action::Action::SetViewport {
        start_utc_ms: 1_000,
        end_utc_ms: 11_000,
    });
    app.apply(action::Action::SetPlayhead(11_000));

    app.step_at(0.0, Vec::new());
    app.apply(action::Action::SetPlaying(true));
    assert!(app.viewer.timeline.playing);

    app.step_at(0.05, Vec::new());
    assert!(
        app.viewer.timeline.playing,
        "clicking Play at end_utc_ms ({}) immediately re-paused on the next frame (playhead={})",
        app.viewer.timeline.end_utc_ms, app.viewer.timeline.playhead_utc_ms,
    );
}

#[test]
fn playback_clamps_frame_hitches_and_settles_at_end() {
    let mut app = test_support::TestViewer::empty();
    app.apply(action::Action::SetViewport {
        start_utc_ms: 1_000,
        end_utc_ms: 1_400,
    });
    app.apply(action::Action::SetPlayhead(1_000));
    app.apply(action::Action::SetPlaying(true));

    app.step_at(0.0, Vec::new());
    let before_hitch = app.viewer.timeline.playhead_utc_ms;
    app.step_at(10.0, Vec::new());
    let hitch_advance = app.viewer.timeline.playhead_utc_ms - before_hitch;
    assert!(
        app.viewer.timeline.playing && hitch_advance <= 250,
        "a 10s frame hitch must be clamped to <= 250ms (advanced={hitch_advance}ms, playing={})",
        app.viewer.timeline.playing,
    );

    app.step_at(10.20, Vec::new());
    app.step_at(10.40, Vec::new());
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 1_400);
    assert!(!app.viewer.timeline.playing);
    assert!(
        !app.viewer.take_repaint_request(),
        "settled playback at end_utc_ms must stop requesting repaints"
    );
}

#[test]
fn gps_plot_actions_clamp_options_and_support_undo_redo() {
    let mut app = test_support::TestViewer::with_pane(
        0,
        100_000,
        0,
        100_000,
        pane::Pane::GpsPlot(panes::gps_plot::GpsPlot::default()),
    );
    let pane_id = app.viewer.layout.root().expect("root tile");

    let speed = action::ChannelSpec::raw("gps_speed_heading.gps_speed");
    app.apply(action::Action::SetGpsColor {
        pane_id,
        channel: Some(speed.clone()),
    });
    app.apply(action::Action::SetGpsOptions {
        pane_id,
        max_distance_m: 1,
        full_res_threshold_secs: 600,
        overview_10hz_threshold_secs: 100,
    });

    let gps = |app: &test_support::TestViewer| match app.viewer.layout.tiles.get(pane_id) {
        Some(egui_tiles::Tile::Pane(pane::Pane::GpsPlot(plot))) => plot.clone(),
        other => panic!("expected GpsPlot pane, got {other:?}"),
    };

    assert_eq!(gps(&app).color, Some(speed.clone()));
    assert_eq!(
        gps(&app).max_distance_m,
        panes::gps_plot::filter::MIN_MAX_DISTANCE_M
    );
    assert_eq!(gps(&app).full_res_threshold_secs, 600);
    assert_eq!(gps(&app).overview_10hz_threshold_secs, 600);

    app.apply(action::Action::Undo);
    assert_eq!(
        gps(&app).max_distance_m,
        panes::gps_plot::filter::DEFAULT_MAX_DISTANCE_M
    );
    assert_eq!(gps(&app).color, Some(speed.clone()));

    app.apply(action::Action::Undo);
    assert_eq!(gps(&app).color, None);

    app.apply(action::Action::Redo);
    assert_eq!(gps(&app).color, Some(speed));
}
