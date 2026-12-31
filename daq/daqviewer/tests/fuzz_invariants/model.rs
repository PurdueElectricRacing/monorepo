use crate::common;

#[test]
fn fuzz_viewer_model_state_machine_invariants() {
    let mut rng = fastrand::Rng::with_seed(42);
    let (mut viewer, pane_ids) = common::seed_viewer();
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
        match rng.usize(0..18) {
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
                let action = if rng.bool() {
                    daqviewer::action::Action::SetViewport {
                        start_utc_ms: a,
                        end_utc_ms: b,
                    }
                } else {
                    daqviewer::action::Action::PreviewViewport {
                        start_utc_ms: a,
                        end_utc_ms: b,
                    }
                };
                viewer.apply(action, &mut effects);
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
                    _ => common::f32_range(&mut rng, 0.5, 2.5),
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
                let failed_before: Vec<_> = viewer
                    .tile_states
                    .iter()
                    .filter_map(|(key, state)| {
                        matches!(state, daqviewer::model::TileLoadState::Failed(_))
                            .then_some(key.clone())
                    })
                    .collect();
                let lod = if rng.bool() {
                    daqcore::query::LodSelection::Auto
                } else {
                    daqcore::query::LodSelection::Forced(daqcore::series::LodTier::FullRes)
                };
                let _ = viewer.query_signal(signal, lod, &mut effects);
                for eff in &effects {
                    let daqviewer::effect::Effect::FetchTile(key) = eff;
                    assert!(
                        !failed_before.contains(key),
                        "step {step}: FetchTile emitted for already-failed tile {key:?}"
                    );
                    assert!(
                        !in_flight.contains(key),
                        "step {step}: duplicate FetchTile emitted for in-flight tile {key:?}"
                    );
                    assert_eq!(
                        viewer.tile_states.get(key),
                        Some(&daqviewer::model::TileLoadState::InFlight),
                        "step {step}: FetchTile must record tile {key:?} as InFlight"
                    );
                    in_flight.push(key.clone());
                }
            }
            14 => {
                if !in_flight.is_empty() {
                    let idx = rng.usize(0..in_flight.len());
                    let key = in_flight.swap_remove(idx);
                    if rng.bool() {
                        let series = common::make_fuzz_series(&mut rng, key.lod);
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileLoaded {
                            key,
                            series,
                        });
                    } else {
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileFailed {
                            key,
                            error: "network error".to_owned(),
                        });
                    }
                }
            }
            15 => {
                let pane_id = pane_ids[rng.usize(0..pane_ids.len())];
                let slot = match rng.usize(0..3) {
                    0 => daqviewer::action::ScatterSlot::X,
                    1 => daqviewer::action::ScatterSlot::Y,
                    _ => daqviewer::action::ScatterSlot::Color,
                };
                let channel = rng.bool().then(|| daqviewer::action::ChannelSpec {
                    signal: signals[rng.usize(0..signals.len())].clone(),
                    dashed: false,
                });
                viewer.apply(
                    daqviewer::action::Action::SetScatterChannel {
                        pane_id,
                        slot,
                        channel,
                    },
                    &mut effects,
                );
            }
            16 => {
                let pane_id = pane_ids[rng.usize(0..pane_ids.len())];
                viewer.apply(
                    daqviewer::action::Action::SetScatterOptions {
                        pane_id,
                        equal_aspect: rng.bool(),
                        show_g_rings: rng.bool(),
                    },
                    &mut effects,
                );
            }
            _ => {
                viewer.apply(daqviewer::action::Action::Undo, &mut effects);
            }
        }

        if viewer.active_day != prev_day {
            assert!(
                !viewer
                    .tile_states
                    .values()
                    .any(|state| matches!(state, daqviewer::model::TileLoadState::Failed(_))),
                "step {step}: changing active_day ({prev_day:?} -> {:?}) must clear failed tiles",
                viewer.active_day,
            );
        }
        common::assert_model_invariants(&viewer, step);
    }
}
