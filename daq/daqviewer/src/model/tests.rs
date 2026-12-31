use crate::{action, test_support};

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
