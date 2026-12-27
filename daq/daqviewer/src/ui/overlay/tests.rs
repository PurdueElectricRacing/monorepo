use crate::{action, host, model, pane, ui};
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

struct DialogBounds {
    safe: egui::Rect,
    window: egui::Rect,
    footer: egui::Rect,
}

fn run_tall_dialog(
    ctx: &egui::Context,
    dialog_id: egui::Id,
    viewport: egui::Vec2,
    zoom: f32,
    frames: usize,
) -> DialogBounds {
    let mut safe = egui::Rect::NOTHING;
    let mut footer = egui::Rect::NOTHING;

    for _ in 0..frames {
        let _ = ctx.run(raw_input(viewport, false), |ctx| {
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
    }

    let window = ctx
        .memory(|mem| mem.area_rect(dialog_id))
        .expect("dialog rect cached in memory");

    DialogBounds {
        safe,
        window,
        footer,
    }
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
            closed = ui::overlay::show_dialog(
                ctx,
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
        let bounds = run_tall_dialog(
            &ctx,
            egui::Id::new("safe_rect_test_dialog"),
            viewport,
            zoom,
            3,
        );
        assert!(
            contains_rect(bounds.safe, bounds.window),
            "window {:?} exceeded safe_rect {:?} at zoom={zoom}, viewport={viewport:?}",
            bounds.window,
            bounds.safe
        );
        assert!(
            contains_rect(bounds.safe, bounds.footer),
            "footer {:?} clipped outside safe_rect {:?} at zoom={zoom}, viewport={viewport:?}",
            bounds.footer,
            bounds.safe
        );
    }
}

#[test]
fn shrinking_viewport_reclamps_cached_dialog() {
    let ctx = egui::Context::default();
    let dialog_id = egui::Id::new("reclamp_test_dialog");

    let _ = run_tall_dialog(&ctx, dialog_id, egui::vec2(1280.0, 800.0), 1.0, 2);
    let bounds = run_tall_dialog(&ctx, dialog_id, egui::vec2(480.0, 320.0), 1.75, 3);

    assert!(contains_rect(bounds.safe, bounds.window));
    assert!(contains_rect(bounds.safe, bounds.footer));
}

struct BlockingObserverHost {
    observed_blocked: bool,
}

impl host::CustomPaneHost for BlockingObserverHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, _kind: &str, _id: &str) {
        self.observed_blocked = ui::overlay::blocks_canvas_input(ui.ctx());
    }
}

#[test]
fn blocks_canvas_input_for_dialogs_and_popups() {
    let ctx = egui::Context::default();
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let test_pane = pane::Pane::Custom {
        kind: "observer".to_owned(),
        id: "1".to_owned(),
    };
    viewer.layout = egui_tiles::Tree::new_tabs("test_layout", vec![test_pane]);

    let mut observer = BlockingObserverHost {
        observed_blocked: false,
    };
    let mut effects = Vec::new();
    let viewport = egui::vec2(800.0, 600.0);

    let step = |viewer: &mut model::ViewerModel,
                observer: &mut BlockingObserverHost,
                effects: &mut Vec<_>| {
        let _ = ctx.run(raw_input(viewport, false), |ctx| {
            viewer.show(ctx, observer, effects);
        });
        observer.observed_blocked
    };

    assert!(!step(&mut viewer, &mut observer, &mut effects));

    viewer.apply(
        action::Action::OpenOverlay(ui::overlay::Modal::Notice {
            title: "Notice".to_owned(),
            body: "Body".to_owned(),
        }),
        &mut effects,
    );
    assert!(step(&mut viewer, &mut observer, &mut effects));

    viewer.apply(action::Action::CloseOverlay, &mut effects);
    assert!(!step(&mut viewer, &mut observer, &mut effects));

    let popup_id = egui::Id::new("popup_blocking_test");
    let mut popup_blocked = false;
    let _ = ctx.run(raw_input(viewport, false), |ctx| {
        egui::Popup::open_id(ctx, popup_id);
        popup_blocked = ui::overlay::blocks_canvas_input(ctx);
    });
    assert!(popup_blocked);
}
