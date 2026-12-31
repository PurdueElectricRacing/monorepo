use crate::{action, pane, panes, test_support, ui};

const PLOT_CENTER: egui::Pos2 = egui::pos2(400.0, 300.0);

fn raw_samples(samples: &[(i64, f64)]) -> Vec<daqcore::series::RawSample> {
    samples
        .iter()
        .map(|&(utc_ms, value)| daqcore::series::RawSample { utc_ms, value })
        .collect()
}

fn raw_series(samples: &[(i64, f64)]) -> daqcore::series::SignalSeries {
    daqcore::series::SignalSeries::Raw(raw_samples(samples))
}

fn seeded_scatter() -> (test_support::TestViewer, egui_tiles::TileId) {
    let config = panes::scatter_plot::ScatterPlot {
        x: Some(action::ChannelSpec::raw("Imu.Ax")),
        y: Some(action::ChannelSpec::raw("Imu.Ay")),
        color: Some(action::ChannelSpec::raw("Gps.Speed")),
        equal_aspect: false,
        show_g_rings: false,
    };
    let (mut app, tile_id) =
        test_support::TestViewer::with_scatter_plot(0, 10_000, 0, 10_000, config);
    app.load_raw_tile(
        "Imu.Ax",
        raw_samples(&[(1_000, 0.0), (5_000, 500.0), (9_000, 1_000.0)]),
    );
    app.load_raw_tile(
        "Imu.Ay",
        raw_samples(&[(1_000, 0.0), (5_000, 0.5), (9_000, 1.0)]),
    );
    app.load_raw_tile(
        "Gps.Speed",
        raw_samples(&[(1_000, 5.0), (5_000, 15.0), (9_000, 25.0)]),
    );
    // Two frames let egui_plot establish initial auto-bounds from the rendered points.
    app.step(Vec::new());
    app.step(Vec::new());
    (app, tile_id)
}

#[test]
fn align_resamples_rejects_dropouts_preserves_unz_points_and_bounds_comet() {
    // 100 ms cadence with a 2,000 ms dropout gap that exceeds inferred 300 ms staleness.
    let x = raw_series(&[(0, 0.0), (100, 10.0), (200, 20.0), (2_200, 220.0)]);
    let y = raw_series(&[(50, 5.0), (150, 15.0), (1_000, 100.0), (2_200, 220.0)]);
    let z = raw_series(&[(0, 1.0), (200, 3.0)]);

    let points = panes::scatter_plot::align::align_scatter(&x, &y, Some(&z));
    assert!(
        points.iter().all(|pt| pt.utc_ms != 1_000),
        "sample inside dropout gap must not interpolate across stale X span"
    );
    let mid = points
        .iter()
        .find(|pt| pt.utc_ms == 100)
        .expect("aligned point at 100 ms");
    assert!((mid.x - 10.0).abs() < 1e-9);
    assert!((mid.y - 10.0).abs() < 1e-9);
    assert!((mid.z.expect("z at 100 ms") - 2.0).abs() < 1e-9);

    let default_color = egui::Color32::GRAY;
    let (bins, z_range) = panes::scatter_plot::align::bin_color_points(&points, default_color);
    let total_binned: usize = bins.iter().map(|(_, pts)| pts.len()).sum();
    assert_eq!(
        total_binned,
        points.len(),
        "points with z == None must be kept in the default color bin"
    );
    assert!(z_range.is_some());

    assert!(panes::scatter_plot::align::comet_slice(&points, -1).is_none());
    assert!(panes::scatter_plot::align::comet_slice(&points, 10_000).is_none());
    let (head, trail) =
        panes::scatter_plot::align::comet_slice(&points, 2_200).expect("comet at last sample");
    assert_eq!(points[head].utc_ms, 2_200);
    assert!(trail.contains(&head));
}

#[test]
fn channel_and_option_actions_round_trip_undo_redo() {
    let (mut app, tile_id) = test_support::TestViewer::with_scatter_plot(
        0,
        10_000,
        0,
        10_000,
        panes::scatter_plot::ScatterPlot::default(),
    );

    let get_config =
        |viewer: &test_support::TestViewer| match viewer.viewer.layout.tiles.get(tile_id) {
            Some(egui_tiles::Tile::Pane(pane::Pane::ScatterPlot(cfg))) => cfg.clone(),
            other => panic!("expected ScatterPlot pane, got {other:?}"),
        };

    app.apply(action::Action::SetScatterChannel {
        pane_id: tile_id,
        slot: action::ScatterSlot::X,
        channel: Some(action::ChannelSpec::raw("Imu.Ax")),
    });
    app.apply(action::Action::SetScatterOptions {
        pane_id: tile_id,
        equal_aspect: true,
        show_g_rings: true,
    });
    let after = get_config(&app);
    assert_eq!(after.x, Some(action::ChannelSpec::raw("Imu.Ax")));
    assert!(after.equal_aspect && after.show_g_rings);

    app.apply(action::Action::Undo);
    let undone_opts = get_config(&app);
    assert!(!undone_opts.equal_aspect && !undone_opts.show_g_rings);
    assert_eq!(undone_opts.x, Some(action::ChannelSpec::raw("Imu.Ax")));

    app.apply(action::Action::Redo);
    assert_eq!(get_config(&app), after);
}

#[test]
fn local_pan_wheel_zoom_double_click_reset_and_channel_change_reset() {
    let (mut app, tile_id) = seeded_scatter();
    let bounds_override = |app: &test_support::TestViewer| {
        app.viewer
            .pane_states
            .scatter_plot
            .get(&tile_id)
            .and_then(|state| state.bounds_override)
    };
    assert_eq!(bounds_override(&app), None);

    app.wheel(PLOT_CENTER, 4.0);
    let zoomed = bounds_override(&app).expect("wheel zoom should set bounds_override");
    let zoomed_x_span = zoomed.x[1] - zoomed.x[0];
    let zoomed_y_span = zoomed.y[1] - zoomed.y[0];
    assert!(zoomed_x_span > 0.0 && zoomed_x_span < 1_000.0);
    assert!(zoomed_y_span > 0.0 && zoomed_y_span < 1.0);

    // Dragging left and down shifts the visible X and Y windows positively.
    app.drag(
        egui::PointerButton::Primary,
        egui::pos2(440.0, 260.0),
        egui::pos2(360.0, 340.0),
        3,
    );
    let panned = bounds_override(&app).expect("primary drag should keep bounds_override");
    assert!(
        panned.x[0] > zoomed.x[0] && panned.y[0] > zoomed.y[0],
        "panning left/down should shift bounds positively ({panned:?} vs {zoomed:?})"
    );

    app.double_click(PLOT_CENTER);
    assert_eq!(
        bounds_override(&app),
        None,
        "double-click should reset bounds_override"
    );

    app.wheel(PLOT_CENTER, 4.0);
    assert!(bounds_override(&app).is_some());
    app.apply(action::Action::SetScatterChannel {
        pane_id: tile_id,
        slot: action::ScatterSlot::X,
        channel: Some(action::ChannelSpec::raw("Gps.Speed")),
    });
    app.step(Vec::new());
    assert_eq!(
        bounds_override(&app),
        None,
        "changing X channel must automatically reset bounds_override"
    );
}

#[test]
fn click_sets_playhead_to_nearest_normalized_point_and_pauses_playback() {
    let (mut app, _) = seeded_scatter();
    app.apply(action::Action::SetPlayhead(5_000));
    app.apply(action::Action::SetPlaying(true));
    app.step(Vec::new());

    // Upper-right region of the plot is closest to (1000.0, 1.0) at 9,000 ms.
    app.click(egui::pos2(680.0, 140.0));
    assert!(
        !app.viewer.timeline.playing,
        "clicking scatter plot should pause playback"
    );
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 9_000);

    // Lower-left region of the plot is closest to (0.0, 0.0) at 1,000 ms.
    app.click(egui::pos2(140.0, 460.0));
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 1_000);
}

#[test]
fn overlay_blocks_pan_zoom_and_click_to_playhead() {
    let (mut app, tile_id) = seeded_scatter();
    app.apply(action::Action::SetPlayhead(5_000));
    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::Notice {
        title: "Busy".to_owned(),
        body: "Modal open".to_owned(),
    }));
    app.step(Vec::new());

    app.wheel(PLOT_CENTER, 4.0);
    app.drag(
        egui::PointerButton::Primary,
        egui::pos2(440.0, 260.0),
        egui::pos2(360.0, 340.0),
        3,
    );
    app.click(egui::pos2(680.0, 140.0));

    let bounds = app
        .viewer
        .pane_states
        .scatter_plot
        .get(&tile_id)
        .and_then(|state| state.bounds_override);
    assert_eq!(
        bounds, None,
        "overlay must block scatter plot pan and wheel zoom"
    );
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 5_000,
        "overlay must block scatter plot click-to-playhead"
    );
}
