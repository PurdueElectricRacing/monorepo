use std::{num, time};

fn f32_range(rng: &mut fastrand::Rng, lo: f32, hi: f32) -> f32 {
    lo + rng.f32() * (hi - lo)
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

fn seed_viewer() -> (daqviewer::model::ViewerModel, Vec<egui_tiles::TileId>) {
    let mut viewer = daqviewer::model::ViewerModel::new(
        num::NonZeroUsize::new(32).expect("non-zero"),
        num::NonZeroUsize::new(32).expect("non-zero"),
    );

    let mut tiles = egui_tiles::Tiles::default();
    let yt = tiles.insert_pane(daqviewer::pane::Pane::LinePlot { traces: Vec::new() });
    let state = tiles.insert_pane(daqviewer::pane::Pane::StateLane {
        channels: Vec::new(),
    });
    let gps = tiles.insert_pane(daqviewer::pane::Pane::GpsMap { color: None });
    let custom = tiles.insert_pane(daqviewer::pane::Pane::Custom {
        kind: "Bootloader".to_owned(),
        id: "boot-1".to_owned(),
    });
    let root = tiles.insert_tab_tile(vec![yt, state, gps, custom]);
    viewer.layout = egui_tiles::Tree::new("fuzz_layout", root, tiles);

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

    (viewer, vec![yt, state, gps, custom])
}

fn assert_model_invariants(viewer: &daqviewer::model::ViewerModel, step: usize) {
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

#[test]
fn fuzz_viewer_model_state_machine_invariants() {
    let mut rng = fastrand::Rng::with_seed(42);
    let (mut viewer, pane_ids) = seed_viewer();
    let mut in_flight = Vec::new();
    let mut effects = Vec::new();

    let signals = [
        daqcore::query::SignalRef::Raw("Motor.Rpm".to_owned()),
        daqcore::query::SignalRef::Raw("Bms.PackVoltage".to_owned()),
        daqcore::query::SignalRef::Canonical("vehicle_speed".to_owned()),
    ];

    for step in 0..5_000 {
        let prev_day = viewer.active_day.clone();
        effects.clear();
        match rng.usize(0..16) {
            0 => {
                let day = match rng.usize(0..3) {
                    0 => "day-1",
                    1 => "day-2",
                    _ => "day-unknown",
                };
                viewer.apply(
                    daqviewer::action::Action::SelectDay(day.to_owned()),
                    &mut effects,
                );
            }
            1 => {
                let a = rng.i64(-50_000..300_000);
                let b = rng.i64(-50_000..300_000);
                viewer.apply(
                    daqviewer::action::Action::SetViewport {
                        start_utc_ms: a,
                        end_utc_ms: b,
                    },
                    &mut effects,
                );
            }
            2 => {
                let t = rng.i64(-100_000..400_000);
                viewer.apply(daqviewer::action::Action::SetPlayhead(t), &mut effects);
            }
            3 => {
                let playing = rng.bool();
                viewer.apply(daqviewer::action::Action::SetPlaying(playing), &mut effects);
            }
            4 => {
                let rate = match rng.usize(0..6) {
                    0 => 0.0,
                    1 => -2.0,
                    2 => f32::NAN,
                    3 => f32::INFINITY,
                    4 => 0.25,
                    _ => 4.0,
                };
                viewer.apply(
                    daqviewer::action::Action::SetPlaybackRate(rate),
                    &mut effects,
                );
            }
            5 => {
                let pane_id = pane_ids[rng.usize(0..pane_ids.len())];
                let channel = daqviewer::action::ChannelSpec {
                    signal: signals[rng.usize(0..signals.len())].clone(),
                    dashed: rng.bool(),
                };
                viewer.apply(
                    daqviewer::action::Action::AddTrace { pane_id, channel },
                    &mut effects,
                );
            }
            6 => {
                let pane_id = pane_ids[rng.usize(0..pane_ids.len())];
                let channel_idx = rng.usize(0..4);
                viewer.apply(
                    daqviewer::action::Action::RemoveTrace {
                        pane_id,
                        channel_idx,
                    },
                    &mut effects,
                );
            }
            7 => {
                let pane_id = pane_ids[rng.usize(0..pane_ids.len())];
                viewer.apply(daqviewer::action::Action::RemovePane(pane_id), &mut effects);
            }
            8 => {
                let theme = if rng.bool() {
                    daqviewer::ui::theme::Theme::Light
                } else {
                    daqviewer::ui::theme::Theme::Dark
                };
                viewer.apply(daqviewer::action::Action::SetTheme(theme), &mut effects);
            }
            9 => {
                let factor = match rng.usize(0..6) {
                    0 => -1.0,
                    1 => 0.0,
                    2 => f32::NAN,
                    3 => f32::INFINITY,
                    4 => 5.0,
                    _ => f32_range(&mut rng, 0.5, 2.5),
                };
                viewer.apply(
                    daqviewer::action::Action::SetZoomFactor(factor),
                    &mut effects,
                );
            }
            10 => {
                viewer.apply(
                    daqviewer::action::Action::OpenOverlay(daqviewer::ui::overlay::Modal::Notice {
                        title: "Notice".to_owned(),
                        body: "Fuzz".to_owned(),
                    }),
                    &mut effects,
                );
            }
            11 => {
                viewer.apply(daqviewer::action::Action::CloseOverlay, &mut effects);
            }
            12 => {
                // Verify Undo -> Redo round-trips domain snapshot cleanly when undo is available.
                if viewer.undo.can_undo() {
                    let before = (
                        viewer.active_day.clone(),
                        viewer.timeline.start_utc_ms,
                        viewer.timeline.end_utc_ms,
                        viewer.layout.clone(),
                    );
                    viewer.apply(daqviewer::action::Action::Undo, &mut effects);
                    viewer.apply(daqviewer::action::Action::Redo, &mut effects);
                    let after = (
                        viewer.active_day.clone(),
                        viewer.timeline.start_utc_ms,
                        viewer.timeline.end_utc_ms,
                        viewer.layout.clone(),
                    );
                    assert_eq!(before, after, "step {step}: Undo -> Redo must round-trip");
                }
            }
            13 => {
                let signal = &signals[rng.usize(0..signals.len())];
                let _ =
                    viewer.query_signal(signal, daqcore::query::LodSelection::Auto, &mut effects);
                for eff in &effects {
                    let daqviewer::effect::Effect::FetchTile(key) = eff;
                    assert!(
                        !viewer.failed_tiles.contains_key(key),
                        "step {step}: FetchTile emitted for already-failed tile {key:?}"
                    );
                    assert!(
                        !in_flight.contains(key),
                        "step {step}: duplicate FetchTile emitted for in-flight tile {key:?}"
                    );
                    in_flight.push(key.clone());
                }
            }
            14 => {
                if !in_flight.is_empty() {
                    let idx = rng.usize(0..in_flight.len());
                    let key = in_flight.swap_remove(idx);
                    if rng.bool() {
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileLoaded {
                            key,
                            series: daqcore::series::SignalSeries::Raw(Vec::new()),
                        });
                    } else {
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileFailed {
                            key,
                            error: "network error".to_owned(),
                        });
                    }
                }
            }
            _ => {
                viewer.apply(daqviewer::action::Action::Undo, &mut effects);
            }
        }

        if viewer.active_day != prev_day {
            assert!(
                viewer.failed_tiles.is_empty(),
                "step {step}: changing active_day ({prev_day:?} -> {:?}) must clear failed_tiles",
                viewer.active_day,
            );
        }
        assert_model_invariants(&viewer, step);
    }
}

#[test]
fn fuzz_egui_monkey_interaction_invariants() {
    let mut rng = fastrand::Rng::with_seed(42);
    let (mut viewer, _) = seed_viewer();
    let mut custom_host = daqviewer::host::NoopPaneHost;
    let mut effects = Vec::new();
    viewer.apply(
        daqviewer::action::Action::SelectDay("day-1".to_owned()),
        &mut effects,
    );

    let ctx = egui::Context::default();
    let mut time = 0.0_f64;
    let mut pointer_down = false;

    for frame in 0..1_000 {
        let width = f32_range(&mut rng, 360.0, 1280.0);
        let height = f32_range(&mut rng, 280.0, 800.0);
        let mut events = Vec::new();

        match rng.usize(0..10) {
            0 => {
                let zoom = [0.6, 0.75, 1.0, 1.5, 2.0][rng.usize(0..5)];
                viewer.apply(daqviewer::action::Action::SetZoomFactor(zoom), &mut effects);
            }
            1 => {
                viewer.apply(
                    daqviewer::action::Action::OpenOverlay(daqviewer::ui::overlay::Modal::Notice {
                        title: "Notice".to_owned(),
                        body: "Monkey modal".to_owned(),
                    }),
                    &mut effects,
                );
            }
            2 => {
                events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            3..=5 => {
                let pos = egui::pos2(
                    f32_range(&mut rng, 0.0, width),
                    f32_range(&mut rng, 0.0, height),
                );
                events.push(egui::Event::PointerMoved(pos));
                if rng.bool() {
                    pointer_down = !pointer_down;
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: pointer_down,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            6..=7 => {
                let pos = egui::pos2(f32_range(&mut rng, 0.0, width), height - 18.0);
                events.push(egui::Event::PointerMoved(pos));
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, if rng.bool() { 2.0 } else { -2.0 }),
                    modifiers: egui::Modifiers::NONE,
                });
            }
            8 => {
                viewer.apply(
                    daqviewer::action::Action::SetPlaying(rng.bool()),
                    &mut effects,
                );
            }
            _ => {
                let action = if rng.bool() {
                    daqviewer::action::Action::Undo
                } else {
                    daqviewer::action::Action::Redo
                };
                viewer.apply(action, &mut effects);
            }
        }

        let overlay_open_before = viewer.overlay.is_some();
        let viewport_before = (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms);

        time += f32_range(&mut rng, 0.016, 0.5) as f64;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };

        let mut blocked_during_frame = false;
        let _ = ctx.run(input, |ctx| {
            viewer.show(ctx, &mut custom_host, &mut effects);
            blocked_during_frame = daqviewer::ui::overlay::blocks_canvas_input(ctx);
        });

        assert_model_invariants(&viewer, frame);
        if overlay_open_before && viewer.overlay.is_some() {
            assert!(
                blocked_during_frame,
                "frame {frame}: blocks_canvas_input must be true while overlay stays open"
            );
            // Background drags/wheel events must not mutate timeline viewport while modal is open.
            assert_eq!(
                (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
                viewport_before,
                "frame {frame}: timeline viewport changed while overlay was open"
            );
        }
    }

    // Stop playback and close any overlay, then verify demand-driven repainting settles to idle.
    viewer.apply(daqviewer::action::Action::SetPlaying(false), &mut effects);
    viewer.apply(daqviewer::action::Action::CloseOverlay, &mut effects);
    let mut last_delay = time::Duration::ZERO;
    const IDLE_FRAME_DT_SECS: f64 = 0.016;
    const EGUI_ANIMATION_SECS: f64 = 1.0 / 12.0;
    // Step past egui's default Area fade-in animation for hover tooltips.
    const IDLE_SETTLE_FRAMES: usize = (EGUI_ANIMATION_SECS / IDLE_FRAME_DT_SECS) as usize + 2;
    for _ in 0..IDLE_SETTLE_FRAMES {
        time += IDLE_FRAME_DT_SECS;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                viewer.show(ctx, &mut custom_host, &mut effects);
            },
        );
        last_delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("root viewport output")
            .repaint_delay;
    }
    assert!(
        !last_delay.is_zero(),
        "viewer must settle to idle repaint_delay once playback stops (got {last_delay:?})"
    );
}
