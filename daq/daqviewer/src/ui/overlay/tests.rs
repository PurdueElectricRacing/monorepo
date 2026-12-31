use crate::ui;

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
    let dialog_id = egui::Id::unique("escape_popup_test_dialog");
    let popup_id = egui::Id::unique("escape_popup_test_menu");
    let viewport = egui::vec2(800.0, 600.0);

    let run_dialog = |ctx: &egui::Context, escape: bool| -> bool {
        let mut closed = false;
        let mut output = ctx.run_ui(raw_input(viewport, escape), |ui| {
            closed = ui::overlay::show_dialog(
                ui.ctx(),
                ui::overlay::DialogConfig {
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
        output.textures_delta.clear();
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
        let dialog_id = egui::Id::unique("safe_rect_test_dialog");
        let mut safe = egui::Rect::NOTHING;
        let mut footer = egui::Rect::NOTHING;

        for _ in 0..3 {
            let mut output = ctx.run_ui(raw_input(viewport, false), |ui| {
                let ctx = ui.ctx();
                ctx.set_zoom_factor(zoom);
                safe = ui::overlay::safe_rect(ctx);
                let _ = ui::overlay::show_dialog(
                    ctx,
                    ui::overlay::DialogConfig {
                        id: dialog_id,
                        title: "Dialog",
                        default_size: egui::vec2(640.0, 500.0),
                    },
                    |_| {},
                    |ui| {
                        for row in 0..60 {
                            ui.label(format!("Row {row}"));
                        }
                    },
                    |ui| {
                        footer = ui.button("Close").rect;
                    },
                );
            });
            output.textures_delta.clear();
        }

        let window = ctx
            .memory(|mem| mem.area_rect(dialog_id))
            .expect("dialog rect cached in memory");

        assert!(
            contains_rect(safe, window),
            "window {window:?} exceeded safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
        );
        assert!(
            contains_rect(safe, footer),
            "footer {footer:?} clipped outside safe_rect {safe:?} at zoom={zoom}, viewport={viewport:?}"
        );
    }
}
