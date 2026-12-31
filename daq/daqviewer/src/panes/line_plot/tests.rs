use crate::{action, model, pane, panes, test_support, ui};
use std::collections::{HashMap, HashSet};

const PLOT_Y: f32 = 300.0;

fn plot(x: f32) -> egui::Pos2 {
    egui::pos2(x, PLOT_Y)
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
    let specs = [
        action::ChannelSpec::raw("Bms.PackVoltage"),
        action::ChannelSpec::raw("Bms.CellTemp"),
        action::ChannelSpec::raw("Hidden.Signal"),
    ];
    let traces = [
        panes::line_plot::QueriedTrace {
            spec: &specs[0],
            result: query_result(daqcore::series::SignalSeries::Raw(vec![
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
        },
        panes::line_plot::QueriedTrace {
            spec: &specs[1],
            result: query_result(daqcore::series::SignalSeries::Envelope(vec![
                daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: 1_000,
                    min: 10.0,
                    max: 50.0,
                    mean: 30.0,
                },
            ])),
        },
        panes::line_plot::QueriedTrace {
            spec: &specs[2],
            result: query_result(daqcore::series::SignalSeries::Raw(vec![
                daqcore::series::RawSample {
                    utc_ms: 1_000,
                    value: 1e9,
                },
            ])),
        },
    ];

    let mut hidden = HashSet::new();
    hidden.insert(daqcore::query::SignalRef::Raw("Hidden.Signal".to_owned()));
    let timeline = model::TimelineViewport::default();
    let superdbcs = HashMap::new();

    let layout =
        panes::line_plot::axes::YAxisLayout::build(&traces, &hidden, &timeline, &[], &superdbcs);

    assert!(
        layout.is_multi_unit(),
        "unresolved traces get separate Y axes"
    );
    let (p_min, p_max) = layout.primary_bounds;
    assert!(
        p_min.is_finite() && p_max.is_finite() && p_min < 400.0 && p_max > 400.0,
        "flat primary signal should have finite padded bounds around 400.0 (got {p_min}..{p_max})"
    );

    // Envelope min/max [10, 50] with 5% padding becomes [8, 52] and must map onto primary_bounds.
    let sec_tf = layout.transform_for_trace(1);
    let mapped_lo = sec_tf.phys_to_plot(8.0);
    let mapped_hi = sec_tf.phys_to_plot(52.0);
    assert!(
        (mapped_lo - p_min).abs() < 1e-6 && (mapped_hi - p_max).abs() < 1e-6,
        "secondary envelope bounds [8, 52] must map to primary [{p_min}, {p_max}] (got [{mapped_lo}, {mapped_hi}])"
    );
}

fn line_plot_app() -> test_support::TestViewer {
    test_support::TestViewer::with_pane(
        0,
        100_000,
        0,
        100_000,
        pane::Pane::LinePlot {
            traces: vec![action::ChannelSpec::raw("Motor.Rpm")],
        },
    )
}

#[test]
fn right_drag_box_zoom_and_middle_pan_commit_single_undo_and_pause_playback() {
    let mut app = line_plot_app();
    app.apply(action::Action::SetPlaying(true));
    app.step(Vec::new());

    app.drag(egui::PointerButton::Secondary, plot(250.0), plot(550.0), 1);
    assert!(
        !app.viewer.timeline.playing,
        "right-drag box-zoom should pause playback"
    );
    let zoomed = app.viewport();
    assert!(
        zoomed.0 > 0 && zoomed.1 < 100_000 && zoomed.1 - zoomed.0 < 60_000,
        "right-drag should zoom into sub-range (got {zoomed:?})"
    );

    let pan_span = zoomed.1 - zoomed.0;
    app.drag(egui::PointerButton::Middle, plot(450.0), plot(330.0), 4);
    let panned = app.viewport();
    assert!(
        panned.0 > zoomed.0,
        "dragging left should pan viewport forward (got {panned:?} vs {zoomed:?})"
    );
    assert_eq!(panned.1 - panned.0, pan_span, "panning must preserve span");

    app.apply(action::Action::Undo);
    assert_eq!(app.viewport(), zoomed);
    app.apply(action::Action::Undo);
    assert_eq!(app.viewport(), (0, 100_000));
}

#[test]
fn overlay_cancels_plot_gesture_and_blocks_wheel_zoom() {
    let mut app = line_plot_app();
    app.step(Vec::new());

    app.press(egui::PointerButton::Secondary, plot(250.0));
    app.move_to(plot(550.0));
    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::Notice {
        title: "Busy".to_owned(),
        body: "Modal open".to_owned(),
    }));
    app.release(egui::PointerButton::Secondary, plot(550.0));
    app.wheel(plot(400.0), 4.0);

    assert_eq!(
        app.viewport(),
        (0, 100_000),
        "opening an overlay mid-gesture must cancel box-zoom and block wheel zoom"
    );
}
