use crate::{action, effect, pane, panes, test_support, ui};

fn gps_app() -> test_support::TestViewer {
    let mut app = test_support::TestViewer::with_pane(
        0,
        100_000,
        0,
        100_000,
        pane::Pane::GpsPlot(panes::gps_plot::GpsPlot::default()),
    );
    let database = daqcore::superdbc::database::Database::builder()
        .signal("gps_coordinates", "latitude", "deg", Some("gps.lat"))
        .signal("gps_coordinates", "longitude", "deg", Some("gps.lon"))
        .build()
        .expect("valid gps superdbc");
    app.viewer.on_host_event(effect::HostEvent::SuperDbcLoaded {
        sha256: "a".repeat(64),
        database: Box::new(database),
    });

    for (signal_key, samples) in [
        (
            "gps_coordinates.latitude",
            vec![(10_000, 40.4230), (80_000, 40.4250)],
        ),
        (
            "gps_coordinates.longitude",
            vec![(10_000, -86.9220), (80_000, -86.9200)],
        ),
    ] {
        app.viewer.on_host_event(effect::HostEvent::TileLoaded {
            key: daqcore::query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: signal_key.to_owned(),
                lod: daqcore::series::LodTier::FullRes,
            },
            series: test_support::raw_series(&samples),
        });
    }

    app.step(Vec::new());
    app
}

#[test]
fn build_track_filters_glitches_outliers_and_splits_polylines() {
    // Valid track near Purdue with (0, 0) pre-fix, NaN, a far outlier, a >80 m/s single-point
    // glitch, and a >2.5s time gap.
    let lat = test_support::raw_series(&[
        (0, 0.0),
        (500, f64::NAN),
        (1_000, 40.42370),
        (1_500, 40.42375),
        (2_000, 40.42800),
        (2_500, 40.42380),
        (3_000, 41.00000),
        (7_000, 40.42385),
        (7_500, 40.42390),
    ]);
    let lon = test_support::raw_series(&[
        (0, 0.0),
        (500, -86.92120),
        (1_000, -86.92120),
        (1_500, -86.92120),
        (2_000, -86.92120),
        (2_500, -86.92120),
        (3_000, -86.92120),
        (7_000, -86.92120),
        (7_500, -86.92120),
    ]);

    let (pts, _) = panes::gps_plot::filter::build_track(&lat, &lon, None, 1_000.0);
    let kept_ts: Vec<i64> = pts.iter().map(|p| p.utc_ms).collect();
    assert_eq!(kept_ts, vec![1_000, 1_500, 2_500, 7_000, 7_500]);
    assert!(pts[3].gap_before, "4.5s dropout must flag gap_before");

    // Mixed-lock overview bucket (span > 0.01 deg) must be dropped.
    let env_lat = daqcore::series::SignalSeries::Envelope(vec![
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 1_000,
            min: 0.0,
            max: 40.4237,
            mean: 20.2,
        },
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 2_000,
            min: 40.4236,
            max: 40.4238,
            mean: 40.4237,
        },
    ]);
    let env_lon = daqcore::series::SignalSeries::Envelope(vec![daqcore::series::EnvelopeBucket {
        bucket_utc_ms: 2_000,
        min: -86.9213,
        max: -86.9211,
        mean: -86.9212,
    }]);
    let (env_pts, _) = panes::gps_plot::filter::build_track(&env_lat, &env_lon, None, 1_000.0);
    assert_eq!(env_pts.len(), 1);
    assert_eq!(env_pts[0].utc_ms, 2_000);

    // Polylines must not bridge gap_before and must split past vs future styling at playhead.
    let lines = panes::gps_plot::filter::build_polylines(&pts, 1_500, egui::Color32::WHITE);
    assert_eq!(lines.len(), 3);
    assert!(lines[0].width > lines[1].width);
}

#[test]
fn click_seeks_nearest_point_pauses_playback_and_respects_overlay() {
    let mut app = gps_app();
    app.apply(action::Action::SetPlayhead(10_000));
    app.apply(action::Action::SetPlaying(true));

    app.click(egui::pos2(620.0, 160.0));
    assert!(
        !app.viewer.timeline.playing,
        "clicking a GPS point must pause playback"
    );
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 80_000);

    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::Notice {
        title: "Busy".to_owned(),
        body: "Modal open".to_owned(),
    }));
    app.click(egui::pos2(180.0, 440.0));
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 80_000,
        "clicking GPS plot while overlay is open must not move playhead"
    );
}

#[test]
fn double_click_resets_zoom_back_to_auto_bounds() {
    let mut app = gps_app();
    let lower_left = egui::pos2(180.0, 440.0);
    let upper_right = egui::pos2(620.0, 160.0);

    for _ in 0..10 {
        app.wheel(lower_left, 4.0);
    }
    app.apply(action::Action::SetPlayhead(80_000));
    app.click(upper_right);
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 10_000,
        "zoomed-in upper-right click should still resolve to the lower-left point"
    );

    app.double_click(egui::pos2(400.0, 300.0));
    app.click(upper_right);
    assert_eq!(
        app.viewer.timeline.playhead_utc_ms, 80_000,
        "double-click reset must restore egui_plot auto_bounds covering both points"
    );
}
