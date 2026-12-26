use std::num;

fn raw_input(size: egui::Vec2) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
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
fn dialog_stays_within_safe_rect_and_footer_not_clipped_across_zooms_and_viewports() {
    let zooms = [0.75_f32, 1.0, 1.75];
    let viewports = [
        egui::vec2(1280.0, 800.0),
        egui::vec2(640.0, 480.0),
        egui::vec2(480.0, 320.0),
    ];

    for zoom in zooms {
        for viewport in viewports {
            let ctx = egui::Context::default();
            let dialog_id = egui::Id::new("test_tall_dialog");
            let mut footer_rect = egui::Rect::NOTHING;
            let mut safe = egui::Rect::NOTHING;

            for _ in 0..3 {
                let _ = ctx.run(raw_input(viewport), |ctx| {
                    ctx.set_zoom_factor(zoom);
                    safe = daqviewer::ui::overlay_shell::OverlayShell::safe_rect(ctx);
                    let _ = daqviewer::ui::overlay_shell::OverlayShell::show_dialog(
                        ctx,
                        daqviewer::ui::overlay_shell::DialogConfig {
                            id: dialog_id,
                            title: "Tall Dialog",
                            default_size: egui::vec2(600.0, 500.0),
                        },
                        |ui| {
                            ui.strong("Header");
                        },
                        |ui| {
                            for row in 0..60 {
                                ui.label(format!("Body row {row}"));
                            }
                        },
                        |ui| {
                            footer_rect = ui.button("Confirm").rect;
                        },
                    );
                });
            }

            let window_rect = ctx
                .memory(|mem| mem.area_rect(dialog_id))
                .expect("dialog rect cached in egui memory");

            assert!(
                contains_rect(safe, window_rect),
                "window {window_rect:?} escaped safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
            );
            assert!(
                contains_rect(safe, footer_rect),
                "footer {footer_rect:?} clipped outside safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
            );
        }
    }
}

#[test]
fn shrinking_viewport_and_increasing_zoom_reclamps_cached_dialog() {
    let ctx = egui::Context::default();
    let dialog_id = egui::Id::new("test_reclamp_dialog");
    let mut footer_rect = egui::Rect::NOTHING;
    let mut safe = egui::Rect::NOTHING;

    let run_dialog = |ctx: &egui::Context,
                      viewport: egui::Vec2,
                      zoom: f32,
                      safe: &mut egui::Rect,
                      footer_rect: &mut egui::Rect| {
        let _ = ctx.run(raw_input(viewport), |ctx| {
            ctx.set_zoom_factor(zoom);
            *safe = daqviewer::ui::overlay_shell::OverlayShell::safe_rect(ctx);
            let _ = daqviewer::ui::overlay_shell::OverlayShell::show_dialog(
                ctx,
                daqviewer::ui::overlay_shell::DialogConfig {
                    id: dialog_id,
                    title: "Resizable Dialog",
                    default_size: egui::vec2(720.0, 520.0),
                },
                |ui| {
                    ui.strong("Header");
                },
                |ui| {
                    for row in 0..50 {
                        ui.label(format!("Line {row}"));
                    }
                },
                |ui| {
                    *footer_rect = ui.button("Apply").rect;
                },
            );
        });
    };

    for _ in 0..2 {
        run_dialog(
            &ctx,
            egui::vec2(1280.0, 800.0),
            1.0,
            &mut safe,
            &mut footer_rect,
        );
    }

    for _ in 0..3 {
        run_dialog(
            &ctx,
            egui::vec2(520.0, 360.0),
            1.75,
            &mut safe,
            &mut footer_rect,
        );
    }

    let window_rect = ctx
        .memory(|mem| mem.area_rect(dialog_id))
        .expect("dialog rect cached in egui memory");

    assert!(
        contains_rect(safe, window_rect),
        "re-clamped window {window_rect:?} escaped shrunk safe_rect {safe:?}"
    );
    assert!(
        contains_rect(safe, footer_rect),
        "re-clamped footer {footer_rect:?} clipped outside shrunk safe_rect {safe:?}"
    );
}

struct BlockingObserverHost {
    observed_blocked: bool,
}

impl daqviewer::host::CustomPaneHost for BlockingObserverHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, _kind: &str, _id: &str) {
        self.observed_blocked =
            daqviewer::ui::overlay_shell::OverlayShell::blocks_canvas_input(ui.ctx());
    }
}

#[test]
fn blocks_canvas_input_for_dialogs_and_popups() {
    let ctx = egui::Context::default();
    let mut viewer = daqviewer::model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let pane = daqviewer::pane::Pane::Custom {
        kind: "observer".to_owned(),
        id: "1".to_owned(),
    };
    viewer.layout = egui_tiles::Tree::new_tabs("test_layout", vec![pane]);

    let mut host = BlockingObserverHost {
        observed_blocked: false,
    };
    let mut effects = Vec::new();

    let _ = ctx.run(raw_input(egui::vec2(800.0, 600.0)), |ctx| {
        viewer.show(ctx, &mut host, &mut effects);
    });
    assert!(!host.observed_blocked);

    viewer.apply(
        daqviewer::action::Action::OpenOverlay(
            daqviewer::ui::overlay_shell::OverlayModal::Notice {
                title: "Notice".to_owned(),
                body: "Modal body".to_owned(),
            },
        ),
        &mut effects,
    );
    let _ = ctx.run(raw_input(egui::vec2(800.0, 600.0)), |ctx| {
        viewer.show(ctx, &mut host, &mut effects);
    });
    assert!(host.observed_blocked);

    viewer.apply(daqviewer::action::Action::CloseOverlay, &mut effects);
    let _ = ctx.run(raw_input(egui::vec2(800.0, 600.0)), |ctx| {
        viewer.show(ctx, &mut host, &mut effects);
    });
    assert!(!host.observed_blocked);

    let popup_id = egui::Id::new("test_popup_menu");
    let mut popup_blocked = false;
    let _ = ctx.run(raw_input(egui::vec2(800.0, 600.0)), |ctx| {
        egui::Popup::open_id(ctx, popup_id);
        popup_blocked = daqviewer::ui::overlay_shell::OverlayShell::blocks_canvas_input(ctx);
    });
    assert!(popup_blocked);
}
