use crate::{action, effect, host, model, pane, panes, ui};
use std::num;

#[test]
fn axis_domain_round_trips_epoch_timestamps() {
    let origin = 1_807_000_000_000_i64;
    let domain = panes::yt_plot::AxisDomain::TimeUtcMs {
        origin_utc_ms: origin,
    };

    for offset_ms in [0_i64, 1, 250, 12_345, 3_600_000] {
        let utc_ms = origin + offset_ms;
        let x = domain.project_ms(utc_ms);
        assert_eq!(domain.unproject_x(x), utc_ms);
    }

    let formatted = panes::yt_plot::format_x_tick(domain, 1.5, 0.5);
    assert!(formatted.contains('.'), "sub-second ticks include millis");
    let whole = panes::yt_plot::format_x_tick(domain, 2.0, 1.0);
    assert!(!whole.contains('e') && !whole.contains('E'));
}

#[test]
fn setpoint_channel_heuristic_and_explicit_flag() {
    assert!(panes::yt_plot::is_setpoint_channel(
        &action::ChannelSpec::raw("amk.torque_request")
    ));
    assert!(panes::yt_plot::is_setpoint_channel(
        &action::ChannelSpec::raw("vcu.speed_setpoint")
    ));
    assert!(panes::yt_plot::is_setpoint_channel(
        &action::ChannelSpec::raw("inv.torque_cmd")
    ));
    assert!(panes::yt_plot::is_setpoint_channel(
        &action::ChannelSpec::canonical("hv.target_current")
    ));
    assert!(!panes::yt_plot::is_setpoint_channel(
        &action::ChannelSpec::raw("pack_analog.pack_voltage")
    ));

    let mut explicit = action::ChannelSpec::raw("pack_analog.pack_voltage");
    explicit.dashed = true;
    assert!(panes::yt_plot::is_setpoint_channel(&explicit));
}

#[test]
fn envelope_coalescing_preserves_spikes_and_splits_non_finite() {
    let domain = panes::yt_plot::AxisDomain::TimeUtcMs { origin_utc_ms: 0 };
    let mut buckets = Vec::new();
    for i in 0..200_i64 {
        let mut min = 10.0;
        let mut max = 20.0;
        if i == 73 {
            min = -42.5;
        }
        if i == 141 {
            max = 999.25;
        }
        buckets.push(daqcore::series::EnvelopeBucket {
            bucket_utc_ms: i * 1_000,
            min,
            max,
            mean: 15.0,
        });
    }
    buckets.push(daqcore::series::EnvelopeBucket {
        bucket_utc_ms: 200_000,
        min: f64::NAN,
        max: f64::NAN,
        mean: f64::NAN,
    });
    for i in 201..240_i64 {
        buckets.push(daqcore::series::EnvelopeBucket {
            bucket_utc_ms: i * 1_000,
            min: 5.0,
            max: 8.0,
            mean: 6.5,
        });
    }

    let runs = panes::yt_plot::coalesce_envelope_runs(&buckets, domain, 16);
    assert_eq!(runs.len(), 2);
    assert!(runs[0].len() <= 16);

    let global_min = runs[0]
        .iter()
        .map(|pt| pt.min)
        .fold(f64::INFINITY, f64::min);
    let global_max = runs[0]
        .iter()
        .map(|pt| pt.max)
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(global_min, -42.5);
    assert_eq!(global_max, 999.25);
}

#[test]
fn sample_at_utc_ms_picks_nearest_finite_value() {
    let raw = daqcore::series::SignalSeries::Raw(vec![
        daqcore::series::RawSample {
            utc_ms: 1_000,
            value: 10.0,
        },
        daqcore::series::RawSample {
            utc_ms: 2_000,
            value: f64::NAN,
        },
        daqcore::series::RawSample {
            utc_ms: 3_000,
            value: 30.0,
        },
    ]);
    assert_eq!(panes::yt_plot::sample_at_utc_ms(&raw, 1_100), Some(10.0));
    assert_eq!(panes::yt_plot::sample_at_utc_ms(&raw, 1_900), Some(10.0));
    assert_eq!(panes::yt_plot::sample_at_utc_ms(&raw, 2_100), Some(30.0));

    let env = daqcore::series::SignalSeries::Envelope(vec![
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 1_000,
            min: 1.0,
            max: 5.0,
            mean: 3.0,
        },
        daqcore::series::EnvelopeBucket {
            bucket_utc_ms: 2_000,
            min: 4.0,
            max: 8.0,
            mean: 6.0,
        },
    ]);
    assert_eq!(panes::yt_plot::sample_at_utc_ms(&env, 1_800), Some(6.0));
}

#[test]
fn yt_plot_emits_fetch_tile_on_miss_and_renders_raw_and_envelope() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(8).expect("non-zero"),
    );

    let day_id = "2027-04-12-test".to_owned();
    let partition_id = "part-001".to_owned();
    let start_ms = 1_807_000_000_000_i64;
    let end_ms = start_ms + 30_000;

    let snapshot = daqcore::catalog::CatalogSnapshot {
        partitions: vec![daqcore::catalog::PartitionSummary {
            day_id: day_id.clone(),
            descriptor: daqcore::query::PartitionDescriptor {
                partition_id: partition_id.clone(),
                asset_id: "per27".to_owned(),
                superdbc_hash: "abc".to_owned(),
                start_utc_ms: start_ms,
                end_utc_ms: start_ms + 3_600_000,
            },
            clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
        }],
        ..Default::default()
    };
    viewer.on_host_event(effect::HostEvent::CatalogLoaded {
        source: effect::CatalogSource::Local,
        snapshot,
    });

    let mut tiles = egui_tiles::Tiles::default();
    let plot_tile = tiles.insert_pane(pane::Pane::YtPlot {
        traces: vec![action::ChannelSpec::raw("pack.voltage")],
    });
    viewer.layout = egui_tiles::Tree::new("daqviewer_layout", plot_tile, tiles);

    let mut effects = Vec::new();
    viewer.apply(action::Action::SelectDay(day_id), &mut effects);
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: start_ms,
            end_utc_ms: end_ms,
        },
        &mut effects,
    );
    viewer.apply(action::Action::SetPlayhead(start_ms + 10_000), &mut effects);

    let ctx = egui::Context::default();
    let mut custom_host = host::NoopPaneHost;

    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
    assert_eq!(effects.len(), 1);
    let effect::Effect::FetchTile(raw_key) = effects.remove(0);
    assert_eq!(raw_key.partition_id, partition_id);
    assert_eq!(raw_key.signal_key, "pack.voltage");
    assert_eq!(raw_key.lod, daqcore::series::LodTier::FullRes);

    // Second frame while tile is still in-flight must not emit a duplicate fetch.
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
    assert!(effects.is_empty());

    // Deliver Raw series and render cleanly.
    viewer.on_host_event(effect::HostEvent::TileLoaded {
        key: raw_key,
        series: daqcore::series::SignalSeries::Raw(vec![
            daqcore::series::RawSample {
                utc_ms: start_ms,
                value: 400.0,
            },
            daqcore::series::RawSample {
                utc_ms: start_ms + 15_000,
                value: 412.5,
            },
            daqcore::series::RawSample {
                utc_ms: end_ms,
                value: 398.0,
            },
        ]),
    });
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
    assert!(effects.is_empty());

    // Widen viewport beyond 20 minutes to trigger Overview1Hz Envelope fetch and render.
    viewer.apply(
        action::Action::SetViewport {
            start_utc_ms: start_ms,
            end_utc_ms: start_ms + 2_400_000,
        },
        &mut effects,
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
    assert_eq!(effects.len(), 1);
    let effect::Effect::FetchTile(env_key) = effects.remove(0);
    assert_eq!(env_key.lod, daqcore::series::LodTier::Overview1Hz);

    viewer.on_host_event(effect::HostEvent::TileLoaded {
        key: env_key,
        series: daqcore::series::SignalSeries::Envelope(vec![
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: start_ms,
                min: 390.0,
                max: 420.0,
                mean: 405.0,
            },
            daqcore::series::EnvelopeBucket {
                bucket_utc_ms: start_ms + 1_200_000,
                min: 380.0,
                max: 425.0,
                mean: 402.0,
            },
        ]),
    });

    // Render with an active OverlayShell modal to confirm canvas input blocking path stays clean.
    viewer.apply(
        action::Action::OpenOverlay(ui::overlay::Modal::Notice {
            title: "Notice".to_owned(),
            body: "Overlay open".to_owned(),
        }),
        &mut effects,
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut custom_host, &mut effects);
    });
    assert!(effects.is_empty());
}
