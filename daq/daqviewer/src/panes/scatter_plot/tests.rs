use crate::{action, effect, pane, panes, test_support, ui};

fn raw_series(samples: &[(i64, f64)]) -> daqcore::series::SignalSeries {
    daqcore::series::SignalSeries::Raw(
        samples
            .iter()
            .map(|&(utc_ms, value)| daqcore::series::RawSample { utc_ms, value })
            .collect(),
    )
}

fn scatter_app() -> test_support::TestViewer {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 0, 100_000);
    let mut tiles = egui_tiles::Tiles::default();
    let plot_id = tiles.insert_pane(pane::Pane::ScatterPlot(panes::scatter_plot::ScatterPlot {
        x: Some(action::ChannelSpec::raw("Motor.Rpm")),
        y: Some(action::ChannelSpec::raw("Bms.PackVoltage")),
        color: None,
        equal_aspect: false,
        show_g_rings: false,
    }));
    app.viewer.layout =
        egui_tiles::Tree::new(egui::Id::unique("scatter_plot_test_layout"), plot_id, tiles);

    for (signal, samples) in [
        ("Motor.Rpm", vec![(10_000, 0.0), (80_000, 100.0)]),
        ("Bms.PackVoltage", vec![(10_000, 0.0), (80_000, 100.0)]),
    ] {
        app.viewer.on_host_event(effect::HostEvent::TileLoaded {
            key: daqcore::query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: signal.to_owned(),
                lod: daqcore::series::LodTier::FullRes,
            },
            series: raw_series(&samples),
        });
    }

    app.step(Vec::new());
    app
}

#[test]
fn align_scatter_interpolates_rejects_dropouts_caps_points_and_slices_comet() {
    let x = raw_series(&[
        (0, 0.0),
        (100, 10.0),
        (150, f64::NAN),
        (200, 20.0),
        (20_000, 200.0),
    ]);
    let y = raw_series(&[(50, 10.0), (150, 30.0), (250, 50.0), (20_000, 400.0)]);

    let pts = panes::scatter_plot::align::align_scatter(&x, &y, None);
    let at = |t: i64| pts.iter().find(|p| p.utc_ms == t);

    let p50 = at(50).expect("interpolated at t=50");
    assert!((p50.x - 5.0).abs() < 1e-9 && (p50.y - 10.0).abs() < 1e-9);

    let p100 = at(100).expect("interpolated at t=100");
    assert!((p100.x - 10.0).abs() < 1e-9 && (p100.y - 20.0).abs() < 1e-9);

    assert!(
        at(250).is_none(),
        "sample inside a 19.8s X dropout must be rejected rather than bridged"
    );
    assert!(at(20_000).is_some());

    let env = daqcore::series::SignalSeries::Envelope(vec![daqcore::series::EnvelopeBucket {
        bucket_utc_ms: 100,
        min: 0.0,
        max: 10.0,
        mean: 5.0,
    }]);
    assert!(panes::scatter_plot::align::align_scatter(&env, &y, None).is_empty());

    let dense: Vec<(i64, f64)> = (0..5_000).map(|i| (i * 10, i as f64)).collect();
    let dense_series = raw_series(&dense);
    let capped = panes::scatter_plot::align::align_scatter(&dense_series, &dense_series, None);
    assert!(capped.len() <= 4_000 && !capped.is_empty());

    assert!(panes::scatter_plot::align::comet_slice(&pts, 40).is_none());
    assert!(panes::scatter_plot::align::comet_slice(&pts, 5_000).is_none());
    let (play_idx, range) =
        panes::scatter_plot::align::comet_slice(&pts, 160).expect("comet active at t=160");
    assert_eq!(pts[play_idx].utc_ms, 150);
    assert_eq!(pts[*range.start()].utc_ms, 50);
    assert_eq!(*range.end(), play_idx);
}

#[test]
fn click_seeks_nearest_point_pauses_playback_and_respects_overlay() {
    let mut app = scatter_app();
    app.apply(action::Action::SetPlayhead(10_000));
    app.apply(action::Action::SetPlaying(true));

    app.click(egui::pos2(620.0, 160.0));
    assert!(
        !app.viewer.timeline.playing,
        "clicking a scatter point must pause playback"
    );
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 80_000);

    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::Notice {
        title: "Busy".to_owned(),
        body: "Modal open".to_owned(),
    }));
    app.click(egui::pos2(180.0, 440.0));
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 80_000,
        "clicking scatter plot while overlay is open must not move playhead"
    );
}

#[test]
fn double_click_resets_zoom_back_to_auto_bounds() {
    let mut app = scatter_app();
    let lower_left = egui::pos2(180.0, 440.0);
    let upper_right = egui::pos2(620.0, 160.0);

    // Zoom deeply into the lower-left point so the upper-right pixel is still closer to (0, 0).
    for _ in 0..10 {
        app.wheel(lower_left, 4.0);
    }
    app.apply(action::Action::SetPlayhead(80_000));
    app.click(upper_right);
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 10_000,
        "zoomed-in upper-right click should still resolve to the lower-left point"
    );

    // Advance past egui's multi-click window, then double-click to reset back to auto-bounds.
    let center = egui::pos2(400.0, 300.0);
    app.step_at(2.0, Vec::new());
    app.click(center);
    app.click(center);
    app.step_at(4.0, Vec::new());

    app.click(upper_right);
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 80_000,
        "double-click reset must restore egui_plot auto_bounds covering both points"
    );
}
