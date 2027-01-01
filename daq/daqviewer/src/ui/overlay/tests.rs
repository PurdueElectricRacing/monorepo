use crate::{action, ui};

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

fn click_events(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn copy_fallback_modal_clamps_across_zooms_and_emits_download() {
    let payload = action::CopyOrDownloadPayload {
        title: "Copy Link".to_owned(),
        filename: "share_link.txt".to_owned(),
        mime: "text/plain".to_owned(),
        text: "http://10.0.0.5:3000/?day=2027-04-12&start=1000&end=9000".to_owned(),
    };
    let modal = ui::overlay::Modal::CopyFallback(payload.clone());

    for (zoom, viewport) in [
        (0.75_f32, egui::vec2(960.0, 600.0)),
        (1.0, egui::vec2(640.0, 480.0)),
        (1.75, egui::vec2(480.0, 320.0)),
    ] {
        let ctx = egui::Context::default();
        let mut safe = egui::Rect::NOTHING;
        let mut pending_actions = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(raw_input(viewport, false), |ui| {
                ui.ctx().set_zoom_factor(zoom);
                safe = ui::overlay::safe_rect(ui.ctx());
                let _ = modal.show(ui.ctx(), &mut pending_actions);
            });
            output.textures_delta.clear();
        }
        let window = ctx
            .memory(|mem| mem.area_rect(egui::Id::unique("daqviewer_copy_fallback_overlay")))
            .expect("copy fallback rect cached in memory");
        assert!(
            contains_rect(safe, window),
            "copy fallback window {window:?} exceeded safe_rect {safe:?} at zoom={zoom}"
        );
    }

    let ctx = egui::Context::default();
    let viewport = egui::vec2(800.0, 600.0);
    let mut pending_actions = Vec::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(raw_input(viewport, false), |ui| {
            let _ = modal.show(ui.ctx(), &mut pending_actions);
        });
        output.textures_delta.clear();
    }
    let window = ctx
        .memory(|mem| mem.area_rect(egui::Id::unique("daqviewer_copy_fallback_overlay")))
        .expect("copy fallback rect cached in memory");
    // Footer Download button sits at the bottom-left inside the window frame.
    let download_pos = egui::pos2(window.left() + 56.0, window.bottom() - 18.0);
    let mut click_input = raw_input(viewport, false);
    click_input.events = click_events(download_pos);
    let mut closed = false;
    let mut output = ctx.run_ui(click_input, |ui| {
        closed = modal.show(ui.ctx(), &mut pending_actions);
    });
    output.textures_delta.clear();

    assert!(!closed, "Download should leave manual copy dialog open");
    assert_eq!(
        pending_actions,
        vec![action::Action::DownloadFile {
            filename: payload.filename,
            mime: payload.mime,
            bytes: payload.text.into_bytes(),
        }]
    );
}

#[test]
fn load_errors_modal_emits_retry_and_closes() {
    let modal = ui::overlay::Modal::LoadErrors {
        entries: vec![
            ui::overlay::LoadErrorEntry {
                label: "Catalog (Remote)".to_owned(),
                error: "HTTP 503".to_owned(),
            },
            ui::overlay::LoadErrorEntry {
                label: "Tile p1 · pack.voltage (1hz)".to_owned(),
                error: "timeout".to_owned(),
            },
        ],
    };

    let ctx = egui::Context::default();
    let viewport = egui::vec2(800.0, 600.0);
    let mut pending_actions = Vec::new();
    let mut safe = egui::Rect::NOTHING;
    for _ in 0..2 {
        let mut output = ctx.run_ui(raw_input(viewport, false), |ui| {
            safe = ui::overlay::safe_rect(ui.ctx());
            let _ = modal.show(ui.ctx(), &mut pending_actions);
        });
        output.textures_delta.clear();
    }
    let window = ctx
        .memory(|mem| mem.area_rect(egui::Id::unique("daqviewer_load_errors_overlay")))
        .expect("load errors rect cached in memory");
    assert!(contains_rect(safe, window));

    let retry_pos = egui::pos2(window.left() + 32.0, window.bottom() - 18.0);
    let mut click_input = raw_input(viewport, false);
    click_input.events = click_events(retry_pos);
    let mut closed = false;
    let mut output = ctx.run_ui(click_input, |ui| {
        closed = modal.show(ui.ctx(), &mut pending_actions);
    });
    output.textures_delta.clear();

    assert!(closed, "clicking Retry should close the Load Errors modal");
    assert_eq!(pending_actions, vec![action::Action::RetryFailedFetches]);
}
