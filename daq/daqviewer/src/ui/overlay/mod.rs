#[cfg(test)]
mod tests;

const SAFE_MARGIN: f32 = 16.0;
const CHROME_OVERHEAD: egui::Vec2 = egui::vec2(24.0, 48.0);
const DEFAULT_FOOTER_HEIGHT: f32 = 36.0;
const NOTICE_DEFAULT_SIZE: egui::Vec2 = egui::vec2(420.0, 260.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Modal {
    Notice { title: String, body: String },
}

impl Modal {
    pub fn show(&self, ctx: &egui::Context) -> bool {
        match self {
            Self::Notice { title, body } => {
                let mut close_clicked = false;
                let closed = show_dialog(
                    ctx,
                    DialogConfig {
                        id: egui::Id::unique("daqviewer_notice_overlay"),
                        title,
                        default_size: NOTICE_DEFAULT_SIZE,
                    },
                    |_| {},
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
    let dialog_active =
        ctx.data(|data| data.get_temp::<u64>(active_pass_id())) == Some(ctx.cumulative_pass_nr());
    dialog_active || egui::Popup::is_any_open(ctx)
}

/// Render a clamped, resizable foreground dialog with pinned header, scrolling body, and pinned footer.
/// Marks the overlay active for this pass so canvas input is blocked, and returns true if the user closed it.
pub fn show_dialog(
    ctx: &egui::Context,
    config: DialogConfig<'_>,
    header_ui: impl FnOnce(&mut egui::Ui),
    body_ui: impl FnOnce(&mut egui::Ui),
    footer_ui: impl FnOnce(&mut egui::Ui),
) -> bool {
    set_active(ctx, true);

    let popup_was_open = egui::Popup::is_any_open(ctx);
    let safe = safe_rect(ctx);
    // Reserve window frame and title bar overhead so the outer rect stays within safe_rect.
    let max_inner = (safe.size() - CHROME_OVERHEAD).max(egui::Vec2::ZERO);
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
        .min_size(egui::Vec2::ZERO)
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
        let header_top = ui.cursor().top();
        header_ui(ui);
        if ui.cursor().top() > header_top {
            ui.separator();
        }

        let body_height = (ui.available_height() - reserved_footer).max(0.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_width(0.0)
            .min_scrolled_height(0.0)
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

    let popup_is_open = egui::Popup::is_any_open(ctx);
    let escape_pressed = !popup_was_open
        && !popup_is_open
        && ctx.memory(|mem| mem.focused().is_none())
        && ctx.input(|input| input.key_pressed(egui::Key::Escape));

    !open || escape_pressed
}

fn active_pass_id() -> egui::Id {
    egui::Id::unique("daqviewer_overlay_active_pass")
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
