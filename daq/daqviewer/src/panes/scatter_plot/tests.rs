use crate::{action, effect, pane, panes, test_support};

fn raw_series(points: &[(i64, f64)]) -> daqcore::series::SignalSeries {
    daqcore::series::SignalSeries::Raw(
        points
            .iter()
            .map(|&(utc_ms, value)| daqcore::series::RawSample { utc_ms, value })
            .collect(),
    )
}

#[test]
fn align_interpolates_offsets_and_rejects_staleness_gaps() {
    let x = raw_series(&[(0, 0.0), (100, 10.0), (200, 20.0), (2_000, 200.0)]);
    let y = raw_series(&[(50, 5.0), (150, 15.0), (2_000, 50.0)]);

    let aligned = panes::scatter_plot::align::align_scatter(&x, &y, None, 250, 4_000);
    assert_eq!(aligned.timestamps_ms, vec![50, 100, 150, 2_000]);
    assert!((aligned.x_vals[0] - 5.0).abs() < 1e-9);
    assert!((aligned.y_vals[0] - 5.0).abs() < 1e-9);
    assert!((aligned.x_vals[1] - 10.0).abs() < 1e-9);
    assert!((aligned.y_vals[1] - 10.0).abs() < 1e-9);
    assert!((aligned.x_vals[2] - 15.0).abs() < 1e-9);
    assert!((aligned.y_vals[2] - 15.0).abs() < 1e-9);
    assert!((aligned.x_vals[3] - 200.0).abs() < 1e-9);
    assert!((aligned.y_vals[3] - 50.0).abs() < 1e-9);
    assert!(aligned.z_vals.is_none());
}

#[test]
fn align_falls_back_to_xy_when_color_channel_has_no_overlap() {
    let x = raw_series(&[(0, 1.0), (100, 2.0)]);
    let y = raw_series(&[(0, 10.0), (100, 20.0)]);
    let z = raw_series(&[(10_000, 5.0), (10_100, 6.0)]);

    let aligned = panes::scatter_plot::align::align_scatter(&x, &y, Some(&z), 250, 4_000);
    assert_eq!(aligned.timestamps_ms, vec![0, 100]);
    assert_eq!(aligned.x_vals, vec![1.0, 2.0]);
    assert_eq!(aligned.y_vals, vec![10.0, 20.0]);
    assert!(aligned.z_vals.is_none());
}

#[test]
fn align_caps_point_count_via_strided_downsampling() {
    let pts: Vec<(i64, f64)> = (0..100).map(|i| (i * 10, i as f64)).collect();
    let x = raw_series(&pts);
    let y = raw_series(&pts);
    let z = raw_series(&pts);

    let aligned = panes::scatter_plot::align::align_scatter(&x, &y, Some(&z), 250, 25);
    assert!(aligned.timestamps_ms.len() <= 25);
    assert_eq!(aligned.timestamps_ms.len(), aligned.x_vals.len());
    assert_eq!(aligned.timestamps_ms.len(), aligned.y_vals.len());
    assert_eq!(
        aligned.z_vals.as_ref().map(Vec::len),
        Some(aligned.timestamps_ms.len())
    );
}

#[test]
fn bounds_respect_equal_aspect_and_g_rings() {
    let x_bounds = panes::scatter_plot::align::compute_axis_bounds(&[-0.5, 0.5]);
    let y_bounds = panes::scatter_plot::align::compute_axis_bounds(&[-0.5, 0.5]);
    let ((x_min, x_max), (y_min, y_max)) = panes::scatter_plot::align::resolve_plot_bounds(
        x_bounds,
        y_bounds,
        true,
        true,
        egui::vec2(600.0, 300.0),
    );
    assert!(y_min <= -1.65 && y_max >= 1.65);
    let ratio = (x_max - x_min) / (y_max - y_min);
    assert!((ratio - 2.0).abs() < 1e-6);
}

#[test]
fn bin_color_points_maps_z_gradient_and_tracks_range() {
    let binned = panes::scatter_plot::align::bin_color_points(
        &[1.0, 2.0, 3.0],
        &[4.0, 5.0, 6.0],
        Some(&[10.0, 20.0, 30.0]),
        egui::Color32::BLUE,
    );
    assert_eq!(binned.z_range, Some((10.0, 30.0)));
    let total: usize = binned.bins.iter().map(|(_, pts)| pts.len()).sum();
    assert_eq!(total, 3);
    assert!(binned.bins.len() >= 2);
}

#[test]
fn comet_slice_tracks_trailing_window_up_to_playhead() {
    let ts = [1_000, 2_000, 3_000, 4_000, 5_000];
    let slice = panes::scatter_plot::align::comet_slice(&ts, 4_500, 2_500).expect("comet");
    assert_eq!(slice.play_idx, 3);
    assert_eq!(slice.trail_range, 1..=3);
}

#[test]
fn scatter_actions_update_channels_options_and_render_with_tiles() {
    let mut harness = test_support::TestViewer::with_day(0, 10_000, 0, 10_000);
    let mut tiles = egui_tiles::Tiles::default();
    let pane_id = tiles.insert_pane(pane::Pane::ScatterPlot {
        x: None,
        y: None,
        color: None,
        equal_aspect: false,
        show_g_rings: false,
    });
    harness.viewer.layout =
        egui_tiles::Tree::new(egui::Id::unique("scatter_plot_test"), pane_id, tiles);

    // Empty state renders without panicking.
    harness.step(Vec::new());

    harness.apply(action::Action::SetScatterChannel {
        pane_id,
        slot: action::ScatterSlot::X,
        channel: Some(action::ChannelSpec::raw("Imu.Ay")),
    });
    harness.apply(action::Action::SetScatterChannel {
        pane_id,
        slot: action::ScatterSlot::Y,
        channel: Some(action::ChannelSpec::raw("Imu.Ax")),
    });
    harness.apply(action::Action::SetScatterChannel {
        pane_id,
        slot: action::ScatterSlot::Color,
        channel: Some(action::ChannelSpec::raw("Gps.Speed")),
    });
    harness.apply(action::Action::SetScatterOptions {
        pane_id,
        equal_aspect: true,
        show_g_rings: true,
    });

    for (signal, samples) in [
        ("Imu.Ay", vec![(1_000, -0.5), (2_000, 0.2), (3_000, 0.8)]),
        ("Imu.Ax", vec![(1_000, 0.3), (2_000, 0.9), (3_000, -0.4)]),
        (
            "Gps.Speed",
            vec![(1_000, 12.0), (2_000, 22.0), (3_000, 30.0)],
        ),
    ] {
        harness.viewer.on_host_event(effect::HostEvent::TileLoaded {
            key: daqcore::query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: signal.to_owned(),
                lod: daqcore::series::LodTier::FullRes,
            },
            series: raw_series(&samples),
        });
    }

    harness.apply(action::Action::SetPlayhead(2_500));
    harness.step(Vec::new());

    // Undo restores previous options.
    harness.apply(action::Action::Undo);
    assert!(matches!(
        harness.viewer.layout.tiles.get(pane_id),
        Some(egui_tiles::Tile::Pane(pane::Pane::ScatterPlot {
            equal_aspect: false,
            show_g_rings: false,
            ..
        }))
    ));
}
