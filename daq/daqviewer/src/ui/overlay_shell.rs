const SAFE_MARGIN: f32 = 16.0;
const CHROME_OVERHEAD: egui::Vec2 = egui::vec2(24.0, 48.0);
const MIN_INNER_SIZE: egui::Vec2 = egui::vec2(80.0, 64.0);
const DEFAULT_FOOTER_HEIGHT: f32 = 36.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlayModal {
    Notice { title: String, body: String },
}

impl OverlayModal {
    pub fn show(&self, ctx: &egui::Context) -> bool {
        match self {
            Self::Notice { title, body } => {
                let mut close_clicked = false;
                let closed = OverlayShell::show_dialog(
                    ctx,
                    DialogConfig {
                        id: egui::Id::new("daqviewer_notice_overlay"),
                        title,
                        default_size: egui::vec2(420.0, 260.0),
                    },
                    |ui| {
                        ui.strong(title);
                    },
                    |ui| {
                        ui.label(body);
                    },
                    |ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                    },
                );
                closed || close_clicked
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DialogConfig<'a> {
    pub id: egui::Id,
    pub title: &'a str,
    pub default_size: egui::Vec2,
}

/// Shared modal container that keeps dialogs inside the viewport across zoom and resize.
pub struct OverlayShell;

impl OverlayShell {
    /// Record whether a modal is open on this pass before panes render so input blocking has no 1-frame lag.
    pub fn set_active(ctx: &egui::Context, active: bool) {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|data| {
            if active {
                data.insert_temp(active_pass_id(), pass);
            } else {
                data.remove_temp::<u64>(active_pass_id());
            }
        });
    }

    pub fn blocks_canvas_input(ctx: &egui::Context) -> bool {
        let dialog_active = ctx.data(|data| data.get_temp::<u64>(active_pass_id()))
            == Some(ctx.cumulative_pass_nr());
        dialog_active || egui::Popup::is_any_open(ctx) || ctx.is_popup_open()
    }

    /// Render a clamped, resizable foreground dialog with pinned header, scrolling body, and pinned footer.
    /// Returns true if the user requested to close the dialog.
    pub fn show_dialog(
        ctx: &egui::Context,
        config: DialogConfig<'_>,
        header_ui: impl FnOnce(&mut egui::Ui),
        body_ui: impl FnOnce(&mut egui::Ui),
        footer_ui: impl FnOnce(&mut egui::Ui),
    ) -> bool {
        Self::set_active(ctx, true);

        let safe = safe_rect(ctx);
        // Reserve window frame and title bar overhead so the outer rect stays within safe_rect.
        let max_inner = (safe.size() - CHROME_OVERHEAD).max(MIN_INNER_SIZE);
        let default_size = config.default_size.min(max_inner);
        let centered_pos = safe.center() - default_size * 0.5;

        let mut open = true;
        let mut window = egui::Window::new(config.title)
            .id(config.id)
            .open(&mut open)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(true)
            .constrain_to(safe)
            .default_pos(centered_pos)
            .default_size(default_size)
            .max_size(max_inner);

        if let Some(cached) = ctx.memory(|mem| mem.area_rect(config.id)) {
            let clamped = clamp_pos(cached, safe);
            if cached.min != clamped {
                window = window.current_pos(clamped);
            }
        }

        let footer_height_id = config.id.with("overlay_footer_height");
        let reserved_footer = ctx
            .data(|data| data.get_temp::<f32>(footer_height_id))
            .unwrap_or(DEFAULT_FOOTER_HEIGHT);

        window.show(ctx, |ui| {
            header_ui(ui);
            ui.separator();

            let body_height = (ui.available_height() - reserved_footer).max(0.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(body_height)
                .show(ui, |ui| {
                    body_ui(ui);
                });

            let footer = ui.scope(|ui| {
                ui.separator();
                footer_ui(ui);
            });
            let measured = footer.response.rect.height() + ui.spacing().item_spacing.y;
            ctx.data_mut(|data| data.insert_temp(footer_height_id, measured));
        });

        let escape_pressed = ctx.memory(|mem| mem.focused().is_none())
            && ctx.input(|input| input.key_pressed(egui::Key::Escape));

        !open || escape_pressed
    }
}

fn active_pass_id() -> egui::Id {
    egui::Id::new("daqviewer_overlay_active_pass")
}

fn safe_rect(ctx: &egui::Context) -> egui::Rect {
    let content = ctx.content_rect();
    let margin_x = SAFE_MARGIN.min((content.width() - 1.0).max(0.0) * 0.5);
    let margin_y = SAFE_MARGIN.min((content.height() - 1.0).max(0.0) * 0.5);
    content.shrink2(egui::vec2(margin_x, margin_y))
}

fn clamp_pos(cached: egui::Rect, safe: egui::Rect) -> egui::Pos2 {
    let width = cached.width().min(safe.width());
    let height = cached.height().min(safe.height());
    let max_x = (safe.max.x - width).max(safe.min.x);
    let max_y = (safe.max.y - height).max(safe.min.y);
    egui::pos2(
        cached.min.x.clamp(safe.min.x, max_x),
        cached.min.y.clamp(safe.min.y, max_y),
    )
}
