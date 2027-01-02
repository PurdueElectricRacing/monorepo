use crate::common;
use std::time;

#[test]
fn fuzz_egui_monkey_interaction_invariants() {
    let mut rng = fastrand::Rng::with_seed(42);
    let (mut viewer, pane_ids) = common::seed_viewer();
    let line_plot_id = pane_ids[0];
    let scatter_plot_id = pane_ids[1];
    let state_lane_id = pane_ids[2];
    let gps_plot_id = pane_ids[3];
    let mut custom_host = daqviewer::host::NoopPaneHost;
    let mut effects = Vec::new();
    viewer.apply(
        daqviewer::action::Action::SelectDay("day-1".to_owned()),
        &mut effects,
    );

    let signals = [
        daqcore::query::SignalRef::Raw("Motor.Rpm".to_owned()),
        daqcore::query::SignalRef::Raw("Bms.PackVoltage".to_owned()),
        daqcore::query::SignalRef::Raw("Bms.CellTemp".to_owned()),
        daqcore::query::SignalRef::Raw("Faults.OverTemp".to_owned()),
        daqcore::query::SignalRef::Raw("Main.CarState".to_owned()),
        daqcore::query::SignalRef::Canonical("vehicle_speed".to_owned()),
    ];
    let discrete_signals = [
        daqcore::query::SignalRef::Raw("Faults.OverTemp".to_owned()),
        daqcore::query::SignalRef::Raw("Main.CarState".to_owned()),
    ];
    let buttons = [
        egui::PointerButton::Primary,
        egui::PointerButton::Secondary,
        egui::PointerButton::Middle,
    ];

    let ctx = egui::Context::default();
    let mut time = 0.0_f64;
    let mut buttons_down = [false; 3];

    for frame in 0..1_000 {
        let width = common::f32_range(&mut rng, 360.0, 1280.0);
        let height = common::f32_range(&mut rng, 280.0, 800.0);
        let mut events = Vec::new();

        match rng.usize(0..17) {
            0 => {
                let zoom = [0.6, 0.75, 1.0, 1.5, 2.0][rng.usize(0..5)];
                viewer.apply(daqviewer::action::Action::SetZoomFactor(zoom), &mut effects);
            }
            1 => {
                viewer.apply(
                    daqviewer::action::Action::OpenOverlay(common::random_modal(&mut rng)),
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
                    common::f32_range(&mut rng, 0.0, width),
                    common::f32_range(&mut rng, 0.0, height),
                );
                events.push(egui::Event::PointerMoved(pos));
                if rng.bool() {
                    let btn_idx = rng.usize(0..buttons.len());
                    buttons_down[btn_idx] = !buttons_down[btn_idx];
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: buttons[btn_idx],
                        pressed: buttons_down[btn_idx],
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            6..=7 => {
                let y = if rng.bool() {
                    height - 18.0
                } else {
                    common::f32_range(&mut rng, 40.0, height - 30.0)
                };
                let pos = egui::pos2(common::f32_range(&mut rng, 0.0, width), y);
                events.push(egui::Event::PointerMoved(pos));
                if rng.usize(0..5) == 0 {
                    events.push(egui::Event::Zoom(if rng.bool() { 1.25 } else { 0.8 }));
                } else {
                    let dx = if rng.usize(0..3) == 0 {
                        common::f32_range(&mut rng, -40.0, 40.0)
                    } else {
                        0.0
                    };
                    let dy = if dx == 0.0 {
                        if rng.bool() { 2.0 } else { -2.0 }
                    } else {
                        0.0
                    };
                    events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(dx, dy),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            8 => {
                viewer.apply(
                    daqviewer::action::Action::SetPlaying(rng.bool()),
                    &mut effects,
                );
            }
            9 => {
                let action = common::random_trace_action(&mut rng, line_plot_id, &signals, true, 4);
                viewer.apply(action, &mut effects);
            }
            10 => {
                let action = common::random_scatter_action(&mut rng, scatter_plot_id, &signals);
                viewer.apply(action, &mut effects);
                viewer.layout.make_active(|id, _| id == scatter_plot_id);
            }
            11 => {
                let action = common::random_gps_action(&mut rng, gps_plot_id, &signals);
                viewer.apply(action, &mut effects);
                viewer.layout.make_active(|id, _| id == gps_plot_id);
            }
            12 => {
                let action = common::random_trace_action(
                    &mut rng,
                    state_lane_id,
                    &discrete_signals,
                    false,
                    3,
                );
                viewer.apply(action, &mut effects);
                viewer.layout.make_active(|id, _| id == state_lane_id);
            }
            13 => {
                if viewer.layout.tiles.len() < 10 {
                    viewer.apply(
                        daqviewer::action::Action::AddPane(common::random_pane(&mut rng)),
                        &mut effects,
                    );
                }
            }
            14 => {
                if rng.bool() {
                    viewer.on_host_event(daqviewer::effect::HostEvent::CatalogFailed {
                        source: daqviewer::effect::CatalogSource::Remote,
                        error: "offline".to_owned(),
                    });
                } else {
                    viewer.apply(daqviewer::action::Action::RetryFailedFetches, &mut effects);
                }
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
        let playing_before = viewer.timeline.playing;
        let playhead_before = viewer.timeline.playhead_utc_ms;

        time += common::f32_range(&mut rng, 0.016, 0.5) as f64;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };

        effects.clear();
        let mut blocked_during_frame = false;
        let mut output = ctx.run_ui(input, |ui| {
            viewer.show(ui, &mut custom_host, &mut effects);
            blocked_during_frame = daqviewer::ui::overlay::blocks_canvas_input(ui.ctx());
        });
        output.textures_delta.clear();

        for effect in effects.drain(..) {
            match effect {
                daqviewer::effect::Effect::FetchTile(key) => {
                    if rng.usize(0..7) == 0 {
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileFailed {
                            key,
                            error: "network error".to_owned(),
                        });
                    } else {
                        let series = common::make_fuzz_series(&mut rng, &key);
                        viewer.on_host_event(daqviewer::effect::HostEvent::TileLoaded {
                            key,
                            series,
                        });
                    }
                }
                daqviewer::effect::Effect::FetchSuperDbc(sha256) => {
                    viewer.on_host_event(daqviewer::effect::HostEvent::SuperDbcFailed {
                        sha256,
                        error: "missing".to_owned(),
                    });
                }
                daqviewer::effect::Effect::RefreshCatalog(source) => {
                    if rng.bool() {
                        viewer.on_host_event(daqviewer::effect::HostEvent::CatalogFailed {
                            source,
                            error: "offline".to_owned(),
                        });
                    }
                }
                daqviewer::effect::Effect::CopyShareUrl => {}
            }
        }

        common::assert_model_invariants(&viewer, frame);
        if overlay_open_before && viewer.overlay.is_some() {
            assert!(
                blocked_during_frame,
                "frame {frame}: blocks_canvas_input must be true while overlay stays open"
            );
            assert_eq!(
                (viewer.timeline.start_utc_ms, viewer.timeline.end_utc_ms),
                viewport_before,
                "frame {frame}: timeline viewport changed while overlay was open"
            );
            if !playing_before {
                assert_eq!(
                    viewer.timeline.playhead_utc_ms, playhead_before,
                    "frame {frame}: playhead changed while overlay was open"
                );
            }
        }
    }

    // Release any held mouse buttons, clear pointer hover, stop playback, and close any overlay
    // before checking that demand-driven repainting settles to idle.
    let mut cleanup_events: Vec<_> = buttons
        .iter()
        .zip(buttons_down)
        .filter(|&(_, down)| down)
        .map(|(&button, _)| egui::Event::PointerButton {
            pos: egui::pos2(400.0, 300.0),
            button,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        })
        .collect();
    cleanup_events.push(egui::Event::PointerGone);
    time += 0.016;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            time: Some(time),
            events: cleanup_events,
            ..Default::default()
        },
        |ui| {
            viewer.show(ui, &mut custom_host, &mut effects);
        },
    );
    output.textures_delta.clear();
    viewer.apply(daqviewer::action::Action::SetPlaying(false), &mut effects);
    viewer.apply(daqviewer::action::Action::CloseOverlay, &mut effects);
    let mut last_delay = time::Duration::ZERO;
    const IDLE_FRAME_DT_SECS: f64 = 0.016;
    const EGUI_ANIMATION_SECS: f64 = 1.0 / 12.0;
    // Step past egui's default Area fade-in animation for hover tooltips.
    const IDLE_SETTLE_FRAMES: usize = (EGUI_ANIMATION_SECS / IDLE_FRAME_DT_SECS) as usize + 2;
    for _ in 0..IDLE_SETTLE_FRAMES {
        time += IDLE_FRAME_DT_SECS;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                viewer.show(ui, &mut custom_host, &mut effects);
            },
        );
        output.textures_delta.clear();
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
