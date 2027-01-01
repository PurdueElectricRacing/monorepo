use crate::{action, pane, panes, test_support, ui};

// Row 0 strip sits below the top bar, pane tab bar, and "+ Lane" header; the label column occupies
// ~270px on the 800x600 test viewport, leaving the strip across roughly x = 280..790.
const STRIP_Y: f32 = 112.0;

fn interval(
    start_utc_ms: i64,
    end_utc_ms: i64,
    raw_int: i64,
    label: &str,
) -> daqcore::series::DiscreteInterval {
    daqcore::series::DiscreteInterval {
        start_utc_ms,
        end_utc_ms,
        raw_int,
        label: label.to_owned(),
    }
}

fn jump_and_apply(
    app: &mut test_support::TestViewer,
    occ: &daqcore::series::DiscreteInterval,
    day_bounds: (i64, i64),
) {
    let mut effects = Vec::new();
    let mut pending = Vec::new();
    {
        let mut ctx = pane::PaneContext {
            timeline: &app.viewer.timeline,
            theme: ui::theme::Theme::Dark,
            partitions: &[],
            query_engine: &mut app.viewer.query_engine,
            tile_states: &mut app.viewer.tile_states,
            effects: &mut effects,
            pending_actions: &mut pending,
        };
        panes::state_lane::interaction::jump_to_occurrence(occ, day_bounds, &mut ctx);
    }
    for act in pending {
        app.apply(act);
    }
}

#[test]
fn occurrence_navigation_and_interval_framing() {
    let intervals = [
        interval(0, 10_000, 0, "OK"),
        interval(10_000, 12_000, 1, "FAULT_A"),
        interval(12_000, 15_000, 2, "FAULT_B"),
        interval(80_000, 80_200, 1, "FAULT_A"),
    ];

    let fault_nav = panes::state_lane::NonEmptyOccurrences::from_intervals(&intervals, true)
        .expect("fault lane has active occurrences");
    assert_eq!(fault_nav.len(), 3, "fault lanes must skip raw_int == 0");
    assert_eq!(fault_nav.counter(5_000), "-/3");
    assert_eq!(fault_nav.next(5_000).start_utc_ms, 10_000);
    assert_eq!(fault_nav.prev(5_000).start_utc_ms, 80_000);
    assert_eq!(
        fault_nav.counter(12_000),
        "2/3",
        "touching boundary must resolve to the later occurrence"
    );
    assert_eq!(fault_nav.next(80_000).start_utc_ms, 10_000);

    let enum_nav = panes::state_lane::NonEmptyOccurrences::from_intervals(&intervals, false)
        .expect("enum lane has occurrences");
    assert_eq!(enum_nav.len(), 4, "enum lanes must retain raw_int == 0");
    assert_eq!(enum_nav.counter(5_000), "1/4");

    // Off-viewport jump must update viewport before playhead so the playhead is not clamped.
    let mut app = test_support::TestViewer::with_day(0, 100_000, 0, 20_000);
    app.apply(action::Action::SetPlaying(true));
    jump_and_apply(&mut app, &intervals[3], (0, 100_000));
    assert!(!app.viewer.timeline.playing);
    assert_eq!(app.viewport(), (79_100, 81_100));
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 80_000);

    let near_end = interval(99_000, 100_000, 1, "FAULT_A");
    jump_and_apply(&mut app, &near_end, (0, 100_000));
    assert_eq!(app.viewport(), (98_000, 100_000));
}

#[test]
fn strip_click_double_click_drag_pan_and_overlay_blocking() {
    let mut app = test_support::TestViewer::with_pane(
        0,
        100_000,
        0,
        100_000,
        pane::Pane::StateLane {
            channels: vec![action::ChannelSpec::raw("Main.CarState")],
        },
    );
    app.load_tile(
        "Main.CarState",
        daqcore::series::LodTier::Discrete,
        daqcore::series::SignalSeries::Discrete(vec![
            interval(0, 20_000, 0, "IDLE"),
            interval(20_000, 40_000, 1, "READY"),
            interval(40_000, 100_000, 2, "DRIVE"),
        ]),
    );
    app.apply(action::Action::SetPlaying(true));
    app.step(Vec::new());

    app.click(egui::pos2(540.0, STRIP_Y));
    assert!(
        !app.viewer.timeline.playing,
        "clicking a lane strip must pause playback"
    );
    assert!(
        (40_000..=60_000).contains(&app.viewer.timeline.playhead_utc_ms),
        "clicking strip midpoint should seek playhead near 50s (got {})",
        app.viewer.timeline.playhead_utc_ms,
    );

    // Double-click inside [20s, 40s] (~30% across the strip) to frame it with 1.5x padding.
    app.double_click(egui::pos2(435.0, STRIP_Y));
    assert_eq!(app.viewport(), (15_000, 45_000));

    app.apply(action::Action::SetPlaying(true));
    app.drag(
        egui::PointerButton::Primary,
        egui::pos2(600.0, STRIP_Y),
        egui::pos2(480.0, STRIP_Y),
        4,
    );
    assert!(
        !app.viewer.timeline.playing,
        "panning a lane strip must pause playback"
    );
    let panned = app.viewport();
    assert!(panned.0 > 15_000 && panned.1 - panned.0 == 30_000);

    app.apply(action::Action::Undo);
    assert_eq!(app.viewport(), (15_000, 45_000));

    let playhead_before = app.viewer.timeline.playhead_utc_ms;
    app.press(egui::PointerButton::Primary, egui::pos2(600.0, STRIP_Y));
    app.move_to(egui::pos2(520.0, STRIP_Y));
    let vp_mid_drag = app.viewport();
    app.open_notice_overlay();
    app.move_to(egui::pos2(420.0, STRIP_Y));
    app.release(egui::PointerButton::Primary, egui::pos2(420.0, STRIP_Y));
    app.click(egui::pos2(650.0, STRIP_Y));
    app.wheel(egui::pos2(540.0, STRIP_Y), 4.0);

    assert_eq!(app.viewport(), vp_mid_drag);
    assert_eq!(app.viewer.timeline.playhead_utc_ms, playhead_before);
}
