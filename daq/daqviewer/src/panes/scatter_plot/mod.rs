mod align;

use crate::{action, pane, ui};
use std::{f64, fmt};

const PICKER_WIDTH: f32 = 260.0;
const PICKER_MAX_HEIGHT: f32 = 260.0;
const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;
const POINT_RADIUS: f32 = 2.4;
const DEFAULT_POINT_ALPHA: f32 = 0.72;
const G_RING_ALPHA: f32 = 0.35;
const G_RING_SEGMENTS: usize = 64;
const G_RING_RADII: [f64; 3] = [0.5, 1.0, 1.5];
const COLORBAR_STEPS: usize = 24;
const COLORBAR_WIDTH: f32 = 96.0;
const COLORBAR_HEIGHT: f32 = 8.0;
const BADGE_BG_ALPHA: f32 = 0.90;
const WHEEL_ZOOM_SENSITIVITY: f64 = 0.004;
const MIN_AXIS_SPAN: f64 = 1e-6;
const MAX_AXIS_SPAN: f64 = 1e9;

struct BoundsOverride {
    x: Option<daqcore::query::SignalRef>,
    y: Option<daqcore::query::SignalRef>,
    equal_aspect: bool,
    show_g_rings: bool,
    bounds: egui_plot::PlotBounds,
}

impl BoundsOverride {
    fn new(config: &ScatterPlot, bounds: egui_plot::PlotBounds) -> Self {
        Self {
            x: config.x.as_ref().map(|spec| spec.signal.clone()),
            y: config.y.as_ref().map(|spec| spec.signal.clone()),
            equal_aspect: config.equal_aspect,
            show_g_rings: config.show_g_rings,
            bounds,
        }
    }

    fn matches(&self, config: &ScatterPlot) -> bool {
        self.x.as_ref() == config.x.as_ref().map(|spec| &spec.signal)
            && self.y.as_ref() == config.y.as_ref().map(|spec| &spec.signal)
            && self.equal_aspect == config.equal_aspect
            && self.show_g_rings == config.show_g_rings
    }
}

#[derive(Default)]
pub struct ScatterPlotState {
    picker: ui::signal_picker::SignalPicker,
    bounds_override: Option<BoundsOverride>,
}

impl fmt::Debug for ScatterPlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScatterPlotState").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScatterPlot {
    pub x: Option<action::ChannelSpec>,
    pub y: Option<action::ChannelSpec>,
    pub color: Option<action::ChannelSpec>,
    pub equal_aspect: bool,
    pub show_g_rings: bool,
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &ScatterPlot,
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    if state
        .bounds_override
        .as_ref()
        .is_some_and(|ov| !ov.matches(config))
    {
        state.bounds_override = None;
    }

    let full_res = daqcore::query::LodSelection::Forced(daqcore::series::LodTier::FullRes);
    let x_res = config
        .x
        .as_ref()
        .map(|spec| ctx.query_signal(&spec.signal, full_res));
    let y_res = config
        .y
        .as_ref()
        .map(|spec| ctx.query_signal(&spec.signal, full_res));
    let z_res = config
        .color
        .as_ref()
        .map(|spec| ctx.query_signal(&spec.signal, full_res));

    let queried = [x_res.as_ref(), y_res.as_ref(), z_res.as_ref()];
    show_header(ui, tile_id, config, &queried, state, ctx);
    ui.separator();
    show_plot(ui, tile_id, config, queried, state, ctx);
}

fn show_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &ScatterPlot,
    queried: &[Option<&daqcore::query::QueryResult>],
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    egui::ScrollArea::horizontal()
        .id_salt(("scatter_plot_header", tile_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                show_channel_pill(
                    ui,
                    tile_id,
                    action::ScatterSlot::X,
                    "X",
                    config.x.as_ref(),
                    state,
                    ctx,
                );
                show_channel_pill(
                    ui,
                    tile_id,
                    action::ScatterSlot::Y,
                    "Y",
                    config.y.as_ref(),
                    state,
                    ctx,
                );
                show_channel_pill(
                    ui,
                    tile_id,
                    action::ScatterSlot::Color,
                    "Z",
                    config.color.as_ref(),
                    state,
                    ctx,
                );
                show_options_menu(ui, tile_id, config, state, ctx);
                ctx.show_tile_load_status(ui, queried.iter().flatten().copied());
            });
        });
}

fn show_channel_pill(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    slot: action::ScatterSlot,
    prefix: &str,
    channel: Option<&action::ChannelSpec>,
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let label = match channel {
        Some(spec) => format!("{prefix}: {}", spec.signal.as_str()),
        None => format!("{prefix}: None"),
    };
    let popup_id = ui.make_persistent_id(("scatter_plot_picker", tile_id, prefix));
    let response = ui.button(egui::RichText::new(label).monospace().small());

    egui::Popup::from_toggle_button_response(&response)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(PICKER_WIDTH);
            ui.set_max_width(PICKER_WIDTH);
            ui.set_max_height(PICKER_MAX_HEIGHT);
            let candidates =
                ui::signal_picker::collect_signals(ctx.partitions, &ctx.query_engine.superdbcs);
            if let Some(candidate) = state.picker.show(
                ui,
                ("scatter_plot_picker_scroll", tile_id, prefix),
                &candidates,
            ) {
                let spec = match candidate.canonical {
                    Some(canonical) => action::ChannelSpec::canonical(canonical),
                    None => action::ChannelSpec::raw(candidate.raw_name),
                };
                ctx.pending_actions.push(action::Action::SetScatterChannel {
                    pane_id: tile_id,
                    slot,
                    channel: Some(spec),
                });
                state.picker.clear();
                egui::Popup::close_id(ui.ctx(), popup_id);
            }
        });
}

fn show_options_menu(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &ScatterPlot,
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    egui::containers::menu::MenuButton::new("…")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            let mut equal_aspect = config.equal_aspect;
            let mut show_g_rings = config.show_g_rings;
            let changed_eq = ui.checkbox(&mut equal_aspect, "1:1 Aspect Ratio").changed();
            let changed_rings = ui.checkbox(&mut show_g_rings, "Show G-Rings").changed();
            if changed_eq || changed_rings {
                ctx.pending_actions.push(action::Action::SetScatterOptions {
                    pane_id: tile_id,
                    equal_aspect,
                    show_g_rings,
                });
            }
            if state.bounds_override.is_some() && ui.button("Reset Axis Zoom").clicked() {
                state.bounds_override = None;
                ui.close();
            }
            if config.color.is_some() && ui.button("Clear Color (Z)").clicked() {
                ctx.pending_actions.push(action::Action::SetScatterChannel {
                    pane_id: tile_id,
                    slot: action::ScatterSlot::Color,
                    channel: None,
                });
                ui.close();
            }
        });
}

fn show_plot(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &ScatterPlot,
    queried: [Option<&daqcore::query::QueryResult>; 3],
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let (Some(x_spec), Some(y_spec)) = (config.x.as_ref(), config.y.as_ref()) else {
        ui.centered_and_justified(|ui| {
            ui.label(
                egui::RichText::new("Select X and Y signals to plot")
                    .italics()
                    .weak(),
            );
        });
        return;
    };

    let [x_res, y_res, z_res] = queried;
    let points = match (
        x_res.and_then(|res| res.series.as_ref()),
        y_res.and_then(|res| res.series.as_ref()),
    ) {
        (Some(x_ser), Some(y_ser)) => {
            align::align_scatter(x_ser, y_ser, z_res.and_then(|res| res.series.as_ref()))
        }
        _ => Vec::new(),
    };

    let palette = ctx.theme.palette();
    let blocked = ui::overlay::blocks_canvas_input(ui.ctx());
    let default_point_color = palette.trace_color(0).gamma_multiply(DEFAULT_POINT_ALPHA);
    let (bins, z_range) = align::bin_color_points(&points, default_point_color);

    let x_label = format_axis_label(&x_spec.signal, ctx.resolve_unit(&x_spec.signal));
    let y_label = format_axis_label(&y_spec.signal, ctx.resolve_unit(&y_spec.signal));
    let auto_bounds = state.bounds_override.is_none();

    // egui_plot derives grid strokes and axis tick colors from override_text_color;
    // keep them subdued so scatter points and the playhead comet stand out.
    let plot_response = ui
        .scope(|ui| {
            ui.visuals_mut().override_text_color =
                Some(palette.muted_text.gamma_multiply(PLOT_GRID_TEXT_ALPHA));

            let mut plot = egui_plot::Plot::new(("scatter_plot", tile_id))
                .x_axis_label(x_label)
                .y_axis_label(y_label)
                .auto_bounds(egui::Vec2b::new(auto_bounds, auto_bounds))
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .allow_double_click_reset(false)
                .show_axes([true, true])
                .show_grid([true, true])
                .show_x(!blocked)
                .show_y(!blocked);
            if config.equal_aspect {
                plot = plot.data_aspect(1.0);
            }

            plot.show(ui, |plot_ui| {
                if let Some(ov) = state.bounds_override.as_ref() {
                    plot_ui.set_plot_bounds(ov.bounds);
                }

                if config.show_g_rings {
                    draw_g_rings(plot_ui, palette.muted_text.gamma_multiply(G_RING_ALPHA));
                }

                for (color, pts) in bins {
                    plot_ui.points(
                        egui_plot::Points::new("", pts)
                            .color(color)
                            .radius(POINT_RADIUS)
                            .allow_hover(false),
                    );
                }

                handle_plot_input(plot_ui, config, &points, state, ctx);
            })
        })
        .inner;

    let frame = *plot_response.transform.frame();
    draw_playhead_comet(ui, &plot_response.transform, &points, ctx);
    if let (Some(z_spec), Some((z_min, z_max))) = (config.color.as_ref(), z_range) {
        let z_unit = ctx.resolve_unit(&z_spec.signal).unwrap_or("");
        draw_z_colorbar(ui, frame, z_min, z_max, z_unit, palette);
    }
}

fn handle_plot_input(
    plot_ui: &egui_plot::PlotUi<'_>,
    config: &ScatterPlot,
    points: &[align::ScatterPoint],
    state: &mut ScatterPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    if ui::overlay::blocks_canvas_input(plot_ui.ctx()) {
        return;
    }

    let response = plot_ui.response();
    if response.double_clicked() {
        state.bounds_override = None;
        return;
    }

    let bounds = plot_ui.plot_bounds();
    let (x_min, x_max) = (bounds.min()[0], bounds.max()[0]);
    let (y_min, y_max) = (bounds.min()[1], bounds.max()[1]);
    if !(x_min.is_finite() && x_max.is_finite() && y_min.is_finite() && y_max.is_finite()) {
        return;
    }
    let x_span = (x_max - x_min).abs().max(MIN_AXIS_SPAN);
    let y_span = (y_max - y_min).abs().max(MIN_AXIS_SPAN);

    let zoom_scale = if response.hovered() {
        let scroll_y = ui::raw_scroll_delta(plot_ui.ctx()).y;
        let zoom_delta = plot_ui.ctx().input(|input| input.zoom_delta());
        if (zoom_delta - 1.0).abs() > 1e-3 {
            Some((1.0 / f64::from(zoom_delta)).clamp(0.25, 4.0))
        } else if scroll_y != 0.0 {
            Some((-f64::from(scroll_y) * WHEEL_ZOOM_SENSITIVITY).exp())
        } else {
            None
        }
    } else {
        None
    };

    if let Some(scale) = zoom_scale {
        let anchor = plot_ui.pointer_coordinate().unwrap_or_else(|| {
            egui_plot::PlotPoint::new(0.5 * (x_min + x_max), 0.5 * (y_min + y_max))
        });
        let new_x_span = (x_span * scale).clamp(MIN_AXIS_SPAN, MAX_AXIS_SPAN);
        let new_y_span = (y_span * scale).clamp(MIN_AXIS_SPAN, MAX_AXIS_SPAN);
        let rx = ((anchor.x - x_min) / x_span).clamp(0.0, 1.0);
        let ry = ((anchor.y - y_min) / y_span).clamp(0.0, 1.0);
        let nx_min = anchor.x - rx * new_x_span;
        let ny_min = anchor.y - ry * new_y_span;
        set_bounds_override(
            state,
            config,
            egui_plot::PlotBounds::from_min_max(
                [nx_min, ny_min],
                [nx_min + new_x_span, ny_min + new_y_span],
            ),
        );
    } else if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        let frame = *plot_ui.transform().frame();
        if (delta.x != 0.0 || delta.y != 0.0) && frame.width() > 0.0 && frame.height() > 0.0 {
            let dx = -f64::from(delta.x) / f64::from(frame.width()) * x_span;
            let dy = f64::from(delta.y) / f64::from(frame.height()) * y_span;
            set_bounds_override(
                state,
                config,
                egui_plot::PlotBounds::from_min_max(
                    [x_min + dx, y_min + dy],
                    [x_max + dx, y_max + dy],
                ),
            );
        }
    }

    if response.clicked()
        && let Some(coord) = plot_ui.pointer_coordinate()
        && let Some(nearest) = nearest_point(points, coord, x_span, y_span)
    {
        if ctx.timeline.playing {
            ctx.pending_actions.push(action::Action::SetPlaying(false));
        }
        ctx.pending_actions
            .push(action::Action::SetPlayhead(nearest.utc_ms));
    }
}

fn set_bounds_override(
    state: &mut ScatterPlotState,
    config: &ScatterPlot,
    bounds: egui_plot::PlotBounds,
) {
    if let Some(ov) = state.bounds_override.as_mut() {
        ov.bounds = bounds;
    } else {
        state.bounds_override = Some(BoundsOverride::new(config, bounds));
    }
}

fn nearest_point(
    points: &[align::ScatterPoint],
    coord: egui_plot::PlotPoint,
    x_span: f64,
    y_span: f64,
) -> Option<&align::ScatterPoint> {
    points.iter().min_by(|a, b| {
        let da = ((a.x - coord.x) / x_span).powi(2) + ((a.y - coord.y) / y_span).powi(2);
        let db = ((b.x - coord.x) / x_span).powi(2) + ((b.y - coord.y) / y_span).powi(2);
        da.total_cmp(&db)
    })
}

fn draw_g_rings(plot_ui: &mut egui_plot::PlotUi<'_>, color: egui::Color32) {
    for radius in G_RING_RADII {
        let pts: Vec<[f64; 2]> = (0..=G_RING_SEGMENTS)
            .map(|i| {
                let theta = i as f64 * f64::consts::TAU / G_RING_SEGMENTS as f64;
                [radius * theta.cos(), radius * theta.sin()]
            })
            .collect();
        plot_ui.line(
            egui_plot::Line::new("", pts)
                .color(color)
                .allow_hover(false),
        );
    }
}

fn draw_playhead_comet(
    ui: &egui::Ui,
    transform: &egui_plot::PlotTransform,
    points: &[align::ScatterPoint],
    ctx: &pane::PaneContext<'_>,
) {
    let Some((play_idx, trail_range)) = align::comet_slice(points, ctx.timeline.playhead_utc_ms)
    else {
        return;
    };

    let frame = *transform.frame();
    let painter = ui.painter_at(frame);
    let playhead_color = ctx.theme.palette().playhead;

    let trail_points: Vec<egui::Pos2> = trail_range
        .map(|idx| {
            let pt = &points[idx];
            transform.position_from_point(&egui_plot::PlotPoint::new(pt.x, pt.y))
        })
        .collect();

    let dot_color = playhead_color.gamma_multiply(0.9);
    for &pos in &trail_points {
        painter.circle_filled(pos, 3.0_f32, dot_color);
    }
    if trail_points.len() >= 2 {
        painter.add(egui::Shape::line(
            trail_points,
            egui::Stroke::new(1.8_f32, playhead_color.gamma_multiply(0.72)),
        ));
    }

    let head_pt = &points[play_idx];
    let head = transform.position_from_point(&egui_plot::PlotPoint::new(head_pt.x, head_pt.y));
    painter.circle_filled(head, 5.2_f32, playhead_color);
    painter.circle_stroke(
        head,
        5.8_f32,
        egui::Stroke::new(1.6_f32, egui::Color32::BLACK),
    );
    painter.circle_stroke(
        head,
        7.0_f32,
        egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
    );
}

fn draw_z_colorbar(
    ui: &egui::Ui,
    frame: egui::Rect,
    z_min: f64,
    z_max: f64,
    unit: &str,
    palette: &ui::theme::Palette,
) {
    if frame.width() < COLORBAR_WIDTH + 32.0 || frame.height() < 48.0 {
        return;
    }
    let painter = ui.painter_at(frame);
    let label = if unit.is_empty() {
        format!("{z_min:.2} .. {z_max:.2}")
    } else {
        format!("{z_min:.2} .. {z_max:.2} {unit}")
    };
    let galley = painter.layout_no_wrap(label, egui::FontId::monospace(10.0), palette.axis_text);
    let pad = egui::vec2(6.0, 4.0);
    let content_w = COLORBAR_WIDTH.max(galley.size().x);
    let box_size = egui::vec2(
        content_w + pad.x * 2.0,
        COLORBAR_HEIGHT + galley.size().y + pad.y * 2.0 + 3.0,
    );
    let rect = egui::Rect::from_min_size(
        egui::pos2(frame.right() - box_size.x - 8.0, frame.top() + 8.0),
        box_size,
    );
    painter.rect(
        rect,
        4.0,
        palette.panel_bg.gamma_multiply(BADGE_BG_ALPHA),
        egui::Stroke::new(1.0_f32, palette.grid_line),
        egui::StrokeKind::Inside,
    );

    let bar_left = rect.left() + pad.x;
    let bar_top = rect.top() + pad.y;
    let step_w = content_w / COLORBAR_STEPS as f32;
    for i in 0..COLORBAR_STEPS {
        let t = i as f32 / (COLORBAR_STEPS - 1) as f32;
        let seg = egui::Rect::from_min_size(
            egui::pos2(bar_left + i as f32 * step_w, bar_top),
            egui::vec2(step_w + 0.5, COLORBAR_HEIGHT),
        );
        painter.rect_filled(seg, 0.0, align::scalar_to_color(t));
    }

    painter.galley(
        egui::pos2(bar_left, bar_top + COLORBAR_HEIGHT + 3.0),
        galley,
        palette.axis_text,
    );
}

fn format_axis_label(signal: &daqcore::query::SignalRef, unit: Option<&str>) -> String {
    match unit {
        Some(unit) if !unit.is_empty() => format!("{} [{unit}]", signal.as_str()),
        _ => signal.as_str().to_owned(),
    }
}
