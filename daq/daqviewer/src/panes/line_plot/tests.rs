use crate::{action, model, pane, panes, test_support, ui};
use std::collections::{HashMap, HashSet};

// Plot canvas sits in the center of the 800x600 viewport between the top bar and timeline bar.
const PLOT_Y: f32 = 300.0;

fn viewer_with_line_plot(
    day_start: i64,
    day_end: i64,
    vp_start: i64,
    vp_end: i64,
) -> model::ViewerModel {
    let mut viewer = test_support::viewer_with_day(day_start, day_end, vp_start, vp_end);
    let mut tiles = egui_tiles::Tiles::default();
    let plot_id = tiles.insert_pane(pane::Pane::LinePlot {
        traces: vec![action::ChannelSpec::raw("Motor.Rpm")],
    });
    viewer.layout = egui_tiles::Tree::new("line_plot_test_layout", plot_id, tiles);
    viewer
}

fn query_result(series: daqcore::series::SignalSeries) -> daqcore::query::QueryResult {
    daqcore::query::QueryResult {
        lod: daqcore::series::LodTier::FullRes,
        series: Some(series),
        missing_tiles: Vec::new(),
        unresolved_partitions: Vec::new(),
    }
}

#[test]
fn axes_layout_handles_multi_unit_scaling_flat_signals_and_envelopes() {
    let traces = vec![
        action::ChannelSpec::raw("Bms.PackVoltage"),
        action::ChannelSpec::raw("Bms.CellTemp"),
        action::ChannelSpec::raw("Hidden.Signal"),
    ];
    let queried = vec![
        // Flat signal (min == max = 400.0) must get finite padded bounds without NaN/inf.
        query_result(daqcore::series::SignalSeries::Raw(vec![
            daqcore::series::RawSample {
                utc_ms: 1_000,
                value: 400.0,
            },
            daqcore::series::RawSample {
                utc_ms: 2_000,
                value: 400.0,
            },
            daqcore::series::RawSample {
                utc_ms: 3_000,
                value: f64::NAN,
            },
        ])),
        // Envelope signal: bounds must use min/max (10..50), not just mean (25..35).
        query_result(daqcore::series::SignalSeries::Envelope(vec![
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: 1_000,
                min: 10.0,
                max: 50.0,
                mean: 30.0,
            },
        ])),
        // Hidden trace with extreme values must not affect any axis bounds.
        query_result(daqcore::series::SignalSeries::Raw(vec![
            daqcore::series::RawSample {
                utc_ms: 1_000,
                value: 1e9,
            },
        ])),
    ];

    let mut hidden = HashSet::new();
    hidden.insert(daqcore::query::SignalRef::Raw("Hidden.Signal".to_owned()));
    let timeline = model::TimelineViewport::default();
    let superdbcs = HashMap::new();

    let layout = panes::line_plot::axes::YAxisLayout::build(
        &traces,
        &queried,
        &hidden,
        &timeline,
        &[],
        &superdbcs,
    );

    assert!(
        layout.is_multi_unit(),
        "unresolved traces get separate Y axes"
    );
    let (p_min, p_max) = layout.primary_bounds;
    assert!(
        p_min.is_finite() && p_max.is_finite() && p_min < 400.0 && p_max > 400.0,
        "flat primary signal should have finite padded bounds around 400.0 (got {p_min}..{p_max})"
    );

    // Secondary trace's padded envelope bounds (10..50 +/- 5% -> 8..52) must map onto primary_bounds.
    let sec_tf = layout.transform_for_trace(1);
    let mapped_lo = sec_tf.phys_to_plot(8.0);
    let mapped_hi = sec_tf.phys_to_plot(52.0);
    assert!(
        (mapped_lo - p_min).abs() < 1e-6 && (mapped_hi - p_max).abs() < 1e-6,
        "secondary envelope bounds [8, 52] must map to primary [{p_min}, {p_max}] (got [{mapped_lo}, {mapped_hi}])"
    );
}

#[test]
fn compute_section_stats_handles_raw_envelope_reversed_and_empty() {
    let raw = daqcore::series::SignalSeries::Raw(vec![
        daqcore::series::RawSample {
            utc_ms: 500,
            value: 999.0,
        },
        daqcore::series::RawSample {
            utc_ms: 1_000,
            value: 10.0,
        },
        daqcore::series::RawSample {
            utc_ms: 1_500,
            value: f64::NAN,
        },
        daqcore::series::RawSample {
            utc_ms: 2_000,
            value: 30.0,
        },
        daqcore::series::RawSample {
            utc_ms: 3_000,
            value: 20.0,
        },
    ]);

    // Reversed bounds (end < start) must normalize cleanly and skip NaN / out-of-window samples.
    let stats = panes::line_plot::interaction::compute_section_stats(&raw, 3_000, 1_000)
        .expect("stats for raw interval");
    assert_eq!(stats.min, 10.0);
    assert_eq!(stats.max, 30.0);
    assert!((stats.mean - 20.0).abs() < 1e-9);
    assert!((stats.delta - 10.0).abs() < 1e-9);

    assert!(
        panes::line_plot::interaction::compute_section_stats(&raw, 4_000, 5_000).is_none(),
        "empty interval must return None"
    );

    let env = daqcore::series::SignalSeries::Envelope(vec![
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 1_000,
            min: 2.0,
            max: 18.0,
            mean: 10.0,
        },
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 2_000,
            min: 5.0,
            max: 25.0,
            mean: 20.0,
        },
    ]);
    let env_stats = panes::line_plot::interaction::compute_section_stats(&env, 1_000, 2_000)
        .expect("stats for envelope interval");
    assert_eq!(env_stats.min, 2.0);
    assert_eq!(env_stats.max, 25.0);
    assert!((env_stats.mean - 15.0).abs() < 1e-9);
    assert!((env_stats.delta - 10.0).abs() < 1e-9);

    let discrete = daqcore::series::SignalSeries::Discrete(Vec::new());
    assert!(panes::line_plot::interaction::compute_section_stats(&discrete, 0, 5_000).is_none());
}

#[test]
fn right_drag_box_zoom_and_middle_pan_commit_single_undo_and_pause_playback() {
    let mut viewer = viewer_with_line_plot(0, 100_000, 0, 100_000);
    let mut effects = Vec::new();
    viewer.apply(action::Action::SetPlaying(true), &mut effects);
    let ctx = egui::Context::default();

    // Frame 0: lay out the LinePlot pane.
    test_support::run_frame(&ctx, &mut viewer, Vec::new(), 0.0);

    // Right-drag across the plot to box-zoom; must pause playback and commit 1 Undo entry.
    let zoom_start = egui::pos2(250.0, PLOT_Y);
    let zoom_end = egui::pos2(550.0, PLOT_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(zoom_start),
            test_support::pointer_button(zoom_start, egui::PointerButton::Secondary, true),
        ],
        0.02,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(zoom_end)],
        0.04,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![test_support::pointer_button(
            zoom_end,
            egui::PointerButton::Secondary,
            false,
        )],
        0.06,
    );

    assert!(
        !viewer.timeline.playing,
        "right-drag box-zoom should pause playback"
    );
    let zoomed = (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms);
    assert!(
        zoomed.0 > 0 && zoomed.1 < 100_000 && zoomed.1 - zoomed.0 < 60_000,
        "right-drag should zoom into sub-range (got {zoomed:?})"
    );

    // Middle-drag pan across 4 frames; must shift viewport while preserving span and need 1 Undo.
    let pan_span = zoomed.1 - zoomed.0;
    let pan_start = egui::pos2(450.0, PLOT_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(pan_start),
            test_support::pointer_button(pan_start, egui::PointerButton::Middle, true),
        ],
        0.10,
    );
    for step in 1..=4 {
        let pos = egui::pos2(450.0 - (step as f32) * 30.0, PLOT_Y);
        test_support::run_frame(
            &ctx,
            &mut viewer,
            vec![egui::Event::PointerMoved(pos)],
            0.10 + (step as f64) * 0.02,
        );
    }
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![test_support::pointer_button(
            egui::pos2(330.0, PLOT_Y),
            egui::PointerButton::Middle,
            false,
        )],
        0.20,
    );

    let panned = (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms);
    assert!(
        panned.0 > zoomed.0,
        "dragging left should pan viewport forward (got {panned:?} vs {zoomed:?})"
    );
    assert_eq!(panned.1 - panned.0, pan_span, "panning must preserve span");

    // 1 Undo reverts the entire 4-frame pan; 2nd Undo reverts the box-zoom.
    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        zoomed
    );
    viewer.apply(action::Action::Undo, &mut effects);
    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (0, 100_000)
    );
}

#[test]
fn overlay_cancels_plot_gesture_and_blocks_wheel_zoom() {
    let mut viewer = viewer_with_line_plot(0, 100_000, 0, 100_000);
    viewer.undo.clear();
    let mut effects = Vec::new();
    let ctx = egui::Context::default();

    let plot_pos = egui::pos2(400.0, PLOT_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(plot_pos)],
        0.0,
    );

    // No-op wheel zoom-out at full day bounds must not push an undo checkpoint.
    test_support::run_frame(
        &ctx,
        &mut viewer,
        test_support::wheel_events(plot_pos, -2.0),
        0.02,
    );
    assert!(
        !viewer.undo.can_undo(),
        "no-op wheel zoom-out at full day bounds must not push undo"
    );

    // Start a right-drag box-zoom, then open an overlay mid-drag and release + scroll wheel.
    let zoom_start = egui::pos2(250.0, PLOT_Y);
    let zoom_end = egui::pos2(550.0, PLOT_Y);
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![
            egui::Event::PointerMoved(zoom_start),
            test_support::pointer_button(zoom_start, egui::PointerButton::Secondary, true),
        ],
        0.04,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        vec![egui::Event::PointerMoved(zoom_end)],
        0.06,
    );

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
        vec![test_support::pointer_button(
            zoom_end,
            egui::PointerButton::Secondary,
            false,
        )],
        0.08,
    );
    test_support::run_frame(
        &ctx,
        &mut viewer,
        test_support::wheel_events(plot_pos, 4.0),
        0.10,
    );

    assert_eq!(
        (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
        (0, 100_000),
        "opening an overlay mid-gesture must cancel box-zoom and block wheel zoom"
    );
}
