use crate::{action, host, model};
use std::num;

#[test]
fn play_at_end_of_viewport_does_not_immediately_repause() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(8).expect("non-zero"),
    );
    let mut custom_host = host::NoopPaneHost;
    let mut effects = Vec::new();
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: 1_000,
            end_utc_ms: 11_000,
        },
        &mut effects,
    );
    viewer.apply(action::Action::SetPlayhead(11_000), &mut effects);

    let ctx = egui::Context::default();

    // Warm up frame 0 at t=0.0, then press Play (SetPlaying(true)).
    let _ = ctx.run(
        egui::RawInput {
            time: Some(0.0),
            ..Default::default()
        },
        |ctx| {
            viewer.show(ctx, &mut custom_host, &mut effects);
        },
    );
    viewer.apply(action::Action::SetPlaying(true), &mut effects);
    assert!(viewer.timeline.playing);

    // Step one 50ms frame — playback should continue instead of immediately re-pausing.
    let _ = ctx.run(
        egui::RawInput {
            time: Some(0.05),
            ..Default::default()
        },
        |ctx| {
            viewer.show(ctx, &mut custom_host, &mut effects);
        },
    );

    assert!(
        viewer.timeline.playing,
        "clicking Play at end_utc_ms ({}) immediately re-paused on the next frame (playhead={})",
        viewer.timeline.end_utc_ms, viewer.timeline.playhead_utc_ms,
    );
}

#[test]
fn playback_clamps_frame_hitches_and_settles_at_end() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(8).expect("non-zero"),
    );
    let mut effects = Vec::new();
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: 1_000,
            end_utc_ms: 1_400,
        },
        &mut effects,
    );
    viewer.apply(action::Action::SetPlayhead(1_000), &mut effects);
    viewer.apply(action::Action::SetPlaying(true), &mut effects);

    let ctx = egui::Context::default();
    let step = |viewer: &mut model::ViewerModel, time: f64| {
        let mut custom_host = host::NoopPaneHost;
        let mut effects = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                viewer.show(ctx, &mut custom_host, &mut effects);
            },
        );
    };

    // Frame 0 establishes baseline time, frame 1 simulates a 10s browser tab hitch.
    step(&mut viewer, 0.0);
    let before_hitch = viewer.timeline.playhead_utc_ms;
    step(&mut viewer, 10.0);
    let hitch_advance = viewer.timeline.playhead_utc_ms - before_hitch;
    assert!(
        viewer.timeline.playing && hitch_advance <= 250,
        "a 10s frame hitch must be clamped to <= 250ms (advanced={hitch_advance}ms, playing={})",
        viewer.timeline.playing,
    );

    // Advance past end_utc_ms — playback must stop and settle to no further repaints.
    step(&mut viewer, 10.20);
    step(&mut viewer, 10.40);
    assert_eq!(viewer.timeline.playhead_utc_ms, 1_400);
    assert!(!viewer.timeline.playing);
    assert!(
        !viewer.take_repaint_request(),
        "settled playback at end_utc_ms must stop requesting repaints"
    );
}
