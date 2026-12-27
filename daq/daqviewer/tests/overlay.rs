use std::num;

fn raw_input(size: egui::Vec2, escape: bool) -> egui::RawInput {
    let mut events = Vec::new();
    if escape {
        events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }
}

fn contains_rect(outer: egui::Rect, inner: egui::Rect) -> bool {
    const EPS: f32 = 1.0;
    inner.min.x >= outer.min.x - EPS
        && inner.min.y >= outer.min.y - EPS
        && inner.max.x <= outer.max.x + EPS
        && inner.max.y <= outer.max.y + EPS
}

#[test]
fn escape_does_not_close_modal_while_popup_is_open() {
    let ctx = egui::Context::default();
    let dialog_id = egui::Id::new("escape_popup_test_dialog");
    let popup_id = egui::Id::new("escape_popup_test_menu");
    let viewport = egui::vec2(800.0, 600.0);

    let run_dialog = |ctx: &egui::Context, escape: bool| -> bool {
        let mut closed = false;
        let _ = ctx.run(raw_input(viewport, escape), |ctx| {
            closed = daqviewer::ui::overlay::show_dialog(
                ctx,
                daqviewer::ui::overlay::DialogConfig {
                    id: dialog_id,
                    title: "Modal",
                    default_size: egui::vec2(400.0, 240.0),
                },
                |_| {},
                |ui| {
                    ui.label("Body");
                },
                |ui| {
                    let _ = ui.button("Close");
                },
            );
        });
        closed
    };

    assert!(!run_dialog(&ctx, false));

    egui::Popup::open_id(&ctx, popup_id);
    assert!(!run_dialog(&ctx, true));

    egui::Popup::close_all(&ctx);
    assert!(run_dialog(&ctx, true));
}

#[test]
fn dialog_stays_within_safe_rect_across_zooms_and_small_viewports() {
    let cases = [
        (0.75_f32, egui::vec2(1280.0, 800.0)),
        (1.0, egui::vec2(640.0, 480.0)),
        (1.75, egui::vec2(480.0, 320.0)),
        (2.0, egui::vec2(320.0, 240.0)),
    ];

    for (zoom, viewport) in cases {
        let ctx = egui::Context::default();
        let dialog_id = egui::Id::new("safe_rect_test_dialog");
        let mut safe = egui::Rect::NOTHING;
        let mut footer_rect = egui::Rect::NOTHING;

        for _ in 0..3 {
            let _ = ctx.run(raw_input(viewport, false), |ctx| {
                ctx.set_zoom_factor(zoom);
                safe = ctx.content_rect().shrink(16.0);
                let _ = daqviewer::ui::overlay::show_dialog(
                    ctx,
                    daqviewer::ui::overlay::DialogConfig {
                        id: dialog_id,
                        title: "Dialog",
                        default_size: egui::vec2(600.0, 500.0),
                    },
                    |_| {},
                    |ui| {
                        for row in 0..60 {
                            ui.label(format!("Row {row}"));
                        }
                    },
                    |ui| {
                        footer_rect = ui.button("Close").rect;
                    },
                );
            });
        }

        let window_rect = ctx
            .memory(|mem| mem.area_rect(dialog_id))
            .expect("dialog rect cached in memory");

        assert!(
            contains_rect(safe, window_rect),
            "window {window_rect:?} exceeded safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
        );
        assert!(
            contains_rect(safe, footer_rect),
            "footer {footer_rect:?} clipped outside safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
        );
    }
}

#[test]
fn shrinking_viewport_reclamps_cached_dialog() {
    let ctx = egui::Context::default();
    let dialog_id = egui::Id::new("reclamp_test_dialog");
    let mut safe = egui::Rect::NOTHING;
    let mut footer_rect = egui::Rect::NOTHING;

    for (viewport, zoom, frames) in [
        (egui::vec2(1280.0, 800.0), 1.0_f32, 2),
        (egui::vec2(480.0, 320.0), 1.75_f32, 3),
    ] {
        for _ in 0..frames {
            let _ = ctx.run(raw_input(viewport, false), |ctx| {
                ctx.set_zoom_factor(zoom);
                safe = ctx.content_rect().shrink(16.0);
                let _ = daqviewer::ui::overlay::show_dialog(
                    ctx,
                    daqviewer::ui::overlay::DialogConfig {
                        id: dialog_id,
                        title: "Dialog",
                        default_size: egui::vec2(720.0, 520.0),
                    },
                    |_| {},
                    |ui| {
                        for row in 0..40 {
                            ui.label(format!("Line {row}"));
                        }
                    },
                    |ui| {
                        footer_rect = ui.button("Apply").rect;
                    },
                );
            });
        }
    }

    let window_rect = ctx
        .memory(|mem| mem.area_rect(dialog_id))
        .expect("dialog rect cached in memory");
    assert!(contains_rect(safe, window_rect));
    assert!(contains_rect(safe, footer_rect));
}

struct BlockingObserverHost {
    observed_blocked: bool,
}

impl daqviewer::host::CustomPaneHost for BlockingObserverHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, _kind: &str, _id: &str) {
        self.observed_blocked = daqviewer::ui::overlay::blocks_canvas_input(ui.ctx());
    }
}

#[test]
fn blocks_canvas_input_for_dialogs_and_popups() {
    let ctx = egui::Context::default();
    let mut viewer = daqviewer::model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let test_pane = daqviewer::pane::Pane::Custom {
        kind: "observer".to_owned(),
        id: "1".to_owned(),
    };
    viewer.layout = egui_tiles::Tree::new_tabs("test_layout", vec![test_pane]);

    let mut observer = BlockingObserverHost {
        observed_blocked: false,
    };
    let mut effects = Vec::new();
    let viewport = egui::vec2(800.0, 600.0);

    let _ = ctx.run(raw_input(viewport, false), |ctx| {
        viewer.show(ctx, &mut observer, &mut effects);
    });
    assert!(!observer.observed_blocked);

    viewer.apply(
        daqviewer::action::Action::OpenOverlay(daqviewer::ui::overlay::Modal::Notice {
            title: "Notice".to_owned(),
            body: "Body".to_owned(),
        }),
        &mut effects,
    );
    let _ = ctx.run(raw_input(viewport, false), |ctx| {
        viewer.show(ctx, &mut observer, &mut effects);
    });
    assert!(observer.observed_blocked);

    viewer.apply(daqviewer::action::Action::CloseOverlay, &mut effects);
    let _ = ctx.run(raw_input(viewport, false), |ctx| {
        viewer.show(ctx, &mut observer, &mut effects);
    });
    assert!(!observer.observed_blocked);

    let popup_id = egui::Id::new("popup_blocking_test");
    let mut popup_blocked = false;
    let _ = ctx.run(raw_input(viewport, false), |ctx| {
        egui::Popup::open_id(ctx, popup_id);
        popup_blocked = daqviewer::ui::overlay::blocks_canvas_input(ctx);
    });
    assert!(popup_blocked);
}
