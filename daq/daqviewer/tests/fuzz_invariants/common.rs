use std::num;

pub fn f32_range(rng: &mut fastrand::Rng, lo: f32, hi: f32) -> f32 {
    lo + rng.f32() * (hi - lo)
}

pub fn random_pane(rng: &mut fastrand::Rng) -> daqviewer::pane::Pane {
    let builtins = daqviewer::action::Action::builtin_panes();
    let idx = rng.usize(0..=builtins.len());
    builtins
        .into_iter()
        .nth(idx)
        .unwrap_or_else(|| daqviewer::pane::Pane::Custom {
            kind: "HIL".to_owned(),
            id: String::new(),
        })
}

pub fn random_modal(rng: &mut fastrand::Rng) -> daqviewer::ui::overlay::Modal {
    match rng.usize(0..3) {
        0 => daqviewer::ui::overlay::Modal::Notice {
            title: "Notice".to_owned(),
            body: "Fuzz".to_owned(),
        },
        1 => daqviewer::ui::overlay::Modal::CopyFallback {
            title: "Share Link".to_owned(),
            text: "https://example.invalid/?day=day-1".to_owned(),
        },
        _ => daqviewer::ui::overlay::Modal::LoadErrors,
    }
}

pub fn random_trace_action(
    rng: &mut fastrand::Rng,
    pane_id: egui_tiles::TileId,
    signals: &[daqcore::query::SignalRef],
    allow_dashed: bool,
    max_remove_idx: usize,
) -> daqviewer::action::Action {
    if rng.bool() {
        let channel = daqviewer::action::ChannelSpec {
            signal: signals[rng.usize(0..signals.len())].clone(),
            dashed: allow_dashed && rng.bool(),
        };
        daqviewer::action::Action::AddTrace { pane_id, channel }
    } else {
        daqviewer::action::Action::RemoveTrace {
            pane_id,
            channel_idx: rng.usize(0..max_remove_idx),
        }
    }
}

pub fn random_gps_action(
    rng: &mut fastrand::Rng,
    pane_id: egui_tiles::TileId,
    signals: &[daqcore::query::SignalRef],
) -> daqviewer::action::Action {
    if rng.bool() {
        let channel = rng.bool().then(|| daqviewer::action::ChannelSpec {
            signal: signals[rng.usize(0..signals.len())].clone(),
            dashed: false,
        });
        daqviewer::action::Action::SetGpsColor { pane_id, channel }
    } else {
        let outlier_radius = [
            daqviewer::panes::gps_plot::OutlierRadius::M250,
            daqviewer::panes::gps_plot::OutlierRadius::M500,
            daqviewer::panes::gps_plot::OutlierRadius::Km1,
            daqviewer::panes::gps_plot::OutlierRadius::Km5,
        ][rng.usize(0..4)];
        let lod_window = [
            daqviewer::panes::gps_plot::LodWindow::Min1,
            daqviewer::panes::gps_plot::LodWindow::Min5,
            daqviewer::panes::gps_plot::LodWindow::Min15,
            daqviewer::panes::gps_plot::LodWindow::Min30,
        ][rng.usize(0..4)];
        daqviewer::action::Action::SetGpsOptions {
            pane_id,
            outlier_radius,
            lod_window,
        }
    }
}

pub fn random_scatter_action(
    rng: &mut fastrand::Rng,
    pane_id: egui_tiles::TileId,
    signals: &[daqcore::query::SignalRef],
) -> daqviewer::action::Action {
    if rng.bool() {
        let slot = match rng.usize(0..3) {
            0 => daqviewer::action::ScatterSlot::X,
            1 => daqviewer::action::ScatterSlot::Y,
            _ => daqviewer::action::ScatterSlot::Color,
        };
        let channel = rng.bool().then(|| daqviewer::action::ChannelSpec {
            signal: signals[rng.usize(0..signals.len())].clone(),
            dashed: false,
        });
        daqviewer::action::Action::SetScatterChannel {
            pane_id,
            slot,
            channel,
        }
    } else {
        daqviewer::action::Action::SetScatterOptions {
            pane_id,
            equal_aspect: rng.bool(),
            show_g_rings: rng.bool(),
        }
    }
}

fn make_partition(
    day_id: &str,
    partition_id: &str,
    start_utc_ms: i64,
    end_utc_ms: i64,
) -> daqcore::catalog::PartitionSummary {
    daqcore::catalog::PartitionSummary {
        day_id: day_id.to_owned(),
        descriptor: daqcore::query::PartitionDescriptor {
            partition_id: partition_id.to_owned(),
            asset_id: "per27".to_owned(),
            superdbc_hash: "a".repeat(64),
            start_utc_ms,
            end_utc_ms,
        },
        clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
    }
}

pub fn make_fuzz_series(
    rng: &mut fastrand::Rng,
    key: &daqcore::query::tile::TileKey,
) -> daqcore::series::SignalSeries {
    let base_ms = 10_000_i64;
    let step_ms = 1_000_i64;
    let count = rng.usize(0..16);
    let flat = rng.usize(0..6) == 0;
    let (base_val, jitter) = match key.signal_key.as_str() {
        "gps_coordinates.latitude" => (40.4237_f64, 0.001_f32),
        "gps_coordinates.longitude" => (-86.9212_f64, 0.001_f32),
        _ => (f32_range(rng, -500.0, 500.0) as f64, 50.0_f32),
    };

    match key.lod {
        daqcore::series::LodTier::FullRes => {
            let mut samples = Vec::with_capacity(count);
            for i in 0..count {
                let value = if rng.usize(0..20) == 0 {
                    if rng.bool() { f64::NAN } else { f64::INFINITY }
                } else if flat {
                    base_val
                } else {
                    base_val + f32_range(rng, -jitter, jitter) as f64
                };
                samples.push(daqcore::series::RawSample {
                    utc_ms: base_ms + i as i64 * step_ms,
                    value,
                });
            }
            daqcore::series::SignalSeries::Raw(samples)
        }
        daqcore::series::LodTier::Overview1Hz | daqcore::series::LodTier::Overview10Hz => {
            let mut buckets = Vec::with_capacity(count);
            for i in 0..count {
                let (min, max, mean) = if rng.usize(0..20) == 0 {
                    (f64::NAN, f64::NAN, f64::NAN)
                } else if flat {
                    (base_val, base_val, base_val)
                } else {
                    let spread = f32_range(rng, 0.0, jitter * 0.8) as f64;
                    let mid = base_val + f32_range(rng, -jitter * 0.6, jitter * 0.6) as f64;
                    (mid - spread, mid + spread, mid)
                };
                buckets.push(daqcore::series::EnvelopeBucket {
                    bucket_utc_ms: base_ms + i as i64 * step_ms,
                    min,
                    max,
                    mean,
                });
            }
            daqcore::series::SignalSeries::Envelope(buckets)
        }
        daqcore::series::LodTier::Discrete => {
            let mut intervals = Vec::with_capacity(count);
            let mut cursor = base_ms;
            for _ in 0..count {
                if rng.usize(0..4) == 0 {
                    cursor += rng.i64(500..4_000);
                }
                let duration = if rng.usize(0..6) == 0 { 0 } else { step_ms };
                let raw_int = rng.i64(0..4);
                let label = match rng.usize(0..8) {
                    0 => String::new(),
                    1 => format!("{}{raw_int}", daqcore::ingest::states::UNKNOWN_LABEL_PREFIX),
                    _ => format!("STATE_{raw_int}"),
                };
                intervals.push(daqcore::series::DiscreteInterval {
                    start_utc_ms: cursor,
                    end_utc_ms: cursor + duration,
                    raw_int,
                    label,
                });
                cursor += duration.max(1);
            }
            daqcore::series::SignalSeries::Discrete(intervals)
        }
    }
}

pub fn seed_viewer() -> (daqviewer::model::ViewerModel, Vec<egui_tiles::TileId>) {
    let mut viewer = daqviewer::model::ViewerModel::new(
        num::NonZeroUsize::new(32).expect("non-zero"),
        num::NonZeroUsize::new(32).expect("non-zero"),
    );

    let mut tiles = egui_tiles::Tiles::default();
    let yt = tiles.insert_pane(daqviewer::pane::Pane::LinePlot {
        traces: vec![
            daqviewer::action::ChannelSpec::raw("Motor.Rpm"),
            daqviewer::action::ChannelSpec {
                signal: daqcore::query::SignalRef::Raw("Bms.PackVoltage".to_owned()),
                dashed: true,
            },
        ],
    });
    let scatter = tiles.insert_pane(daqviewer::pane::Pane::ScatterPlot(
        daqviewer::panes::scatter_plot::ScatterPlot {
            x: Some(daqviewer::action::ChannelSpec::raw("Motor.Rpm")),
            y: Some(daqviewer::action::ChannelSpec::raw("Bms.PackVoltage")),
            color: None,
            equal_aspect: false,
            show_g_rings: false,
        },
    ));
    let state = tiles.insert_pane(daqviewer::pane::Pane::StateLane {
        channels: vec![
            daqviewer::action::ChannelSpec::raw("Faults.OverTemp"),
            daqviewer::action::ChannelSpec::raw("Main.CarState"),
        ],
    });
    let gps = tiles.insert_pane(daqviewer::pane::Pane::GpsPlot(
        daqviewer::panes::gps_plot::GpsPlot::default(),
    ));
    let custom = tiles.insert_pane(daqviewer::pane::Pane::Custom {
        kind: "Bootloader".to_owned(),
        id: "boot-1".to_owned(),
    });
    let right_tabs = tiles.insert_tab_tile(vec![scatter, state, gps, custom]);
    let root = tiles.insert_horizontal_tile(vec![yt, right_tabs]);
    viewer.layout = egui_tiles::Tree::new(egui::Id::unique("fuzz_layout"), root, tiles);

    viewer.on_host_event(daqviewer::effect::HostEvent::CatalogLoaded {
        source: daqviewer::effect::CatalogSource::Local,
        snapshot: daqcore::catalog::CatalogSnapshot {
            partitions: vec![
                make_partition("day-1", "p1", 10_000, 60_000),
                make_partition("day-1", "p2", 65_000, 120_000),
                make_partition("day-2", "p3", 200_000, 260_000),
            ],
            ..Default::default()
        },
    });
    viewer.on_host_event(daqviewer::effect::HostEvent::CatalogLoaded {
        source: daqviewer::effect::CatalogSource::Remote,
        snapshot: daqcore::catalog::CatalogSnapshot {
            partitions: vec![
                make_partition("day-1", "p2", 65_000, 120_000),
                make_partition("day-1", "p4", 125_000, 150_000),
            ],
            ..Default::default()
        },
    });

    let database = daqcore::superdbc::database::Database::builder()
        .signal("gps_coordinates", "latitude", "deg", Some("gps.lat"))
        .signal("gps_coordinates", "longitude", "deg", Some("gps.lon"))
        .fault_signal(
            "Faults",
            "OverTemp",
            daqcore::superdbc::message::FaultPriority::Error,
            None,
        )
        .enum_signal(
            "Main",
            "CarState",
            &[(0, "IDLE"), (1, "READY"), (2, "DRIVE")],
            None,
        )
        .build()
        .expect("valid fuzz superdbc");
    viewer.on_host_event(daqviewer::effect::HostEvent::SuperDbcLoaded {
        sha256: "a".repeat(64),
        database: Box::new(database),
    });

    (viewer, vec![yt, scatter, state, gps, custom])
}

pub fn assert_model_invariants(viewer: &daqviewer::model::ViewerModel, step: usize) {
    assert!(
        viewer.timeline.start_utc_ms <= viewer.timeline.end_utc_ms,
        "step {step}: inverted timeline range {}..{}",
        viewer.timeline.start_utc_ms,
        viewer.timeline.end_utc_ms,
    );
    assert!(
        viewer.timeline.playhead_utc_ms >= viewer.timeline.start_utc_ms
            && viewer.timeline.playhead_utc_ms <= viewer.timeline.end_utc_ms,
        "step {step}: playhead {} outside {}..{}",
        viewer.timeline.playhead_utc_ms,
        viewer.timeline.start_utc_ms,
        viewer.timeline.end_utc_ms,
    );
    assert!(
        viewer.zoom_factor.is_finite()
            && (daqviewer::model::MIN_ZOOM_FACTOR..=daqviewer::model::MAX_ZOOM_FACTOR)
                .contains(&viewer.zoom_factor),
        "step {step}: invalid zoom_factor {}",
        viewer.zoom_factor,
    );
    assert!(
        viewer.timeline.playback_rate.is_finite() && viewer.timeline.playback_rate > 0.0,
        "step {step}: invalid playback_rate {}",
        viewer.timeline.playback_rate,
    );
    assert!(
        !(viewer.timeline.playing && viewer.timeline.end_utc_ms <= viewer.timeline.start_utc_ms),
        "step {step}: playback cannot stay active on empty timeline {}..{}",
        viewer.timeline.start_utc_ms,
        viewer.timeline.end_utc_ms,
    );
}
