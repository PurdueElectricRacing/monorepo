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
