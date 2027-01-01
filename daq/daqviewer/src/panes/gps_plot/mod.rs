mod filter;

use crate::{action, pane, panes, ui};
use std::fmt;

const GPS_LAT_CANONICAL: &str = "gps.lat";
const GPS_LON_CANONICAL: &str = "gps.lon";

const HOVER_CROSSHAIR_ALPHA: f32 = 0.45;
const HOVER_RING_RADIUS: f32 = 5.0;
const HOVER_RING_WIDTH: f32 = 1.6;
const HOVER_BADGE_BG_ALPHA: f32 = 0.90;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OutlierRadius {
    M250,
    #[default]
    M500,
    Km1,
    Km5,
}

impl OutlierRadius {
    const ALL: [Self; 4] = [Self::M250, Self::M500, Self::Km1, Self::Km5];

    fn meters(self) -> f64 {
        match self {
            Self::M250 => 250.0,
            Self::M500 => 500.0,
            Self::Km1 => 1_000.0,
            Self::Km5 => 5_000.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::M250 => "250 m",
            Self::M500 => "500 m",
            Self::Km1 => "1 km",
            Self::Km5 => "5 km",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LodWindow {
    Min1,
    #[default]
    Min5,
    Min15,
    Min30,
}

impl LodWindow {
    const ALL: [Self; 4] = [Self::Min1, Self::Min5, Self::Min15, Self::Min30];

    fn full_res_ms(self) -> i64 {
        match self {
            Self::Min1 => 60_000,
            Self::Min5 => 300_000,
            Self::Min15 => 900_000,
            Self::Min30 => 1_800_000,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Min1 => "1 min",
            Self::Min5 => "5 min",
            Self::Min15 => "15 min",
            Self::Min30 => "30 min",
        }
    }
}

struct GpsViewKey {
    outlier_radius: OutlierRadius,
    partitions: Vec<String>,
}

impl GpsViewKey {
    fn from_context(config: &GpsPlot, partitions: &[daqcore::query::PartitionDescriptor]) -> Self {
        Self {
            outlier_radius: config.outlier_radius,
            partitions: partitions.iter().map(|p| p.partition_id.clone()).collect(),
        }
    }

    fn matches(
        &self,
        config: &GpsPlot,
        partitions: &[daqcore::query::PartitionDescriptor],
    ) -> bool {
        self.outlier_radius == config.outlier_radius
            && self.partitions.len() == partitions.len()
            && self
                .partitions
                .iter()
                .zip(partitions)
                .all(|(id, p)| id == &p.partition_id)
    }
}

#[derive(Default)]
pub struct GpsPlotState {
    picker: ui::signal_picker::SignalPicker,
    last_view: Option<GpsViewKey>,
    is_zoomed: bool,
    reset_bounds: bool,
}

impl fmt::Debug for GpsPlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpsPlotState").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GpsPlot {
    pub color: Option<action::ChannelSpec>,
    pub outlier_radius: OutlierRadius,
    pub lod_window: LodWindow,
}

struct QueriedGps<'a> {
    lat: &'a daqcore::query::QueryResult,
    lon: &'a daqcore::query::QueryResult,
    color: Option<(&'a action::ChannelSpec, &'a daqcore::query::QueryResult)>,
}

impl<'a> QueriedGps<'a> {
    fn results(&self) -> impl IntoIterator<Item = &'a daqcore::query::QueryResult> {
        [
            Some(self.lat),
            Some(self.lon),
            self.color.map(|(_, res)| res),
        ]
        .into_iter()
        .flatten()
    }
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    state: &mut GpsPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    if !state
        .last_view
        .as_ref()
        .is_some_and(|view| view.matches(config, ctx.partitions))
    {
        state.last_view = Some(GpsViewKey::from_context(config, ctx.partitions));
        state.reset_bounds = true;
    }

    let span_ms = ctx
        .timeline
        .end_utc_ms
        .saturating_sub(ctx.timeline.start_utc_ms);
    let lod = daqcore::query::LodSelection::Forced(filter::lod_for_span(
        span_ms,
        config.lod_window.full_res_ms(),
    ));

    let lat_ref = daqcore::query::SignalRef::Canonical(GPS_LAT_CANONICAL.to_owned());
    let lon_ref = daqcore::query::SignalRef::Canonical(GPS_LON_CANONICAL.to_owned());
    let lat_res = ctx.query_signal(&lat_ref, lod);
    let lon_res = ctx.query_signal(&lon_ref, lod);
    let color_res = config
        .color
        .as_ref()
        .map(|spec| (spec, ctx.query_signal(&spec.signal, lod)));

    let queried = QueriedGps {
        lat: &lat_res,
        lon: &lon_res,
        color: color_res.as_ref().map(|(spec, res)| (*spec, res)),
    };
    show_header(ui, tile_id, config, &queried, state, ctx);
    ui.separator();
    show_plot(ui, tile_id, config, &queried, state, ctx);
}

fn show_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    queried: &QueriedGps<'_>,
    state: &mut GpsPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    egui::ScrollArea::horizontal()
        .id_salt(("gps_plot_header", tile_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = match config.color.as_ref() {
                    Some(spec) => format!("Color: {}", spec.signal.as_str()),
                    None => "Color: Solid".to_owned(),
                };
                let response = ui.button(egui::RichText::new(label).monospace().small());
                if let Some(spec) = state.picker.show_popup(
                    ui,
                    &response,
                    ("gps_plot_picker", tile_id),
                    ctx.partitions,
                    &ctx.query_engine.superdbcs,
                    ui::signal_picker::SignalFilter::All,
                ) {
                    ctx.pending_actions.push(action::Action::SetGpsColor {
                        pane_id: tile_id,
                        channel: Some(spec),
                    });
                }

                if ui
                    .add_enabled(state.is_zoomed, egui::Button::new("Fit").small())
                    .on_hover_text("Reset zoom to fit track")
                    .clicked()
                {
                    state.reset_bounds = true;
                }

                show_options_menu(ui, tile_id, config, ctx);
                ctx.show_tile_load_status(ui, queried.results());
            });
        });
}

fn show_options_menu(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    ctx: &mut pane::PaneContext<'_>,
) {
    panes::show_options_menu(ui, |ui| {
        ui.label(egui::RichText::new("Outlier Radius").weak().small());
        ui.horizontal(|ui| {
            for radius in OutlierRadius::ALL {
                if ui
                    .selectable_label(config.outlier_radius == radius, radius.label())
                    .clicked()
                {
                    ctx.pending_actions.push(action::Action::SetGpsOptions {
                        pane_id: tile_id,
                        outlier_radius: radius,
                        lod_window: config.lod_window,
                    });
                }
            }
        });

        ui.label(egui::RichText::new("Full-Res LOD Window").weak().small());
        ui.horizontal(|ui| {
            for window in LodWindow::ALL {
                if ui
                    .selectable_label(config.lod_window == window, window.label())
                    .clicked()
                {
                    ctx.pending_actions.push(action::Action::SetGpsOptions {
                        pane_id: tile_id,
                        outlier_radius: config.outlier_radius,
                        lod_window: window,
                    });
                }
            }
        });

        if config.color.is_some() {
            ui.separator();
            if ui.button("Clear Color").clicked() {
                ctx.pending_actions.push(action::Action::SetGpsColor {
                    pane_id: tile_id,
                    channel: None,
                });
                ui.close();
            }
        }
    });
}

fn show_plot(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    queried: &QueriedGps<'_>,
    state: &mut GpsPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
    let (points, color_range) = match (queried.lat.series.as_ref(), queried.lon.series.as_ref()) {
        (Some(lat), Some(lon)) => filter::build_track(
            lat,
            lon,
            queried.color.and_then(|(_, res)| res.series.as_ref()),
            config.outlier_radius.meters(),
        ),
        _ => (Vec::new(), None),
    };

    if points.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                egui::RichText::new("No GPS fix in active window")
                    .italics()
                    .weak(),
            );
        });
        return;
    }

    let palette = ctx.theme.palette();
    let blocked = ui::overlay::blocks_canvas_input(ui.ctx());
    let polylines = filter::build_polylines(
        &points,
        ctx.timeline.playhead_utc_ms,
        palette.trace_color(0),
    );

    let plot_response = ui
        .scope(|ui| {
            ui.visuals_mut().override_text_color = Some(
                palette
                    .muted_text
                    .gamma_multiply(panes::PLOT_GRID_TEXT_ALPHA),
            );

            egui_plot::Plot::new(("gps_plot", tile_id))
                .x_axis_label("East [m]")
                .y_axis_label("North [m]")
                .data_aspect(1.0)
                .allow_drag(!blocked)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .allow_double_click_reset(!blocked)
                .show_axes([true, true])
                .show_grid([true, true])
                .show_x(!blocked)
                .show_y(!blocked)
                .show(ui, |plot_ui| {
                    if state.reset_bounds {
                        plot_ui.set_auto_bounds(egui::Vec2b::TRUE);
                        state.reset_bounds = false;
                    }

                    for line in polylines {
                        plot_ui.line(
                            egui_plot::Line::new("", line.points)
                                .color(line.color)
                                .width(line.width)
                                .allow_hover(false),
                        );
                    }

                    panes::handle_2d_wheel_zoom(plot_ui);
                    state.is_zoomed = !plot_ui.auto_bounds().all();

                    if blocked {
                        return None;
                    }
                    let coord = plot_ui.pointer_coordinate()?;
                    let idx =
                        panes::nearest_point_index(&points, coord, &plot_ui.plot_bounds(), |pt| {
                            (pt.east_m, pt.north_m)
                        })?;
                    if plot_ui.response().clicked() {
                        panes::seek_playhead(ctx, points[idx].utc_ms);
                    }
                    plot_ui.response().hovered().then_some(idx)
                })
        })
        .inner;

    let frame = *plot_response.transform.frame();
    draw_playhead_marker(ui, &plot_response.transform, &points, ctx);
    if let Some(hovered_idx) = plot_response.inner {
        draw_hover_overlay(
            ui,
            &plot_response.transform,
            points[hovered_idx],
            queried.color.map(|(spec, _)| spec),
            ctx,
        );
    }
    if let (Some((color_spec, _)), Some(range)) = (queried.color, color_range) {
        let unit = ctx.resolve_unit(&color_spec.signal).unwrap_or("");
        panes::color_scale::draw_colorbar(ui, frame, range, unit, palette);
    }
}

fn draw_hover_overlay(
    ui: &egui::Ui,
    transform: &egui_plot::PlotTransform,
    pt: filter::TrackPoint,
    color_spec: Option<&action::ChannelSpec>,
    ctx: &pane::PaneContext<'_>,
) {
    let frame = *transform.frame();
    let painter = ui.painter_at(frame);
    let palette = ctx.theme.palette();
    let pos = transform.position_from_point(&egui_plot::PlotPoint::new(pt.east_m, pt.north_m));

    let crosshair_stroke = egui::Stroke::new(
        1.0_f32,
        palette.muted_text.gamma_multiply(HOVER_CROSSHAIR_ALPHA),
    );
    painter.line_segment(
        [
            egui::pos2(frame.left(), pos.y),
            egui::pos2(frame.right(), pos.y),
        ],
        crosshair_stroke,
    );
    painter.line_segment(
        [
            egui::pos2(pos.x, frame.top()),
            egui::pos2(pos.x, frame.bottom()),
        ],
        crosshair_stroke,
    );

    let ring_color = pt.color.map_or(palette.trace_color(0), |(_, c)| c);
    painter.circle_stroke(
        pos,
        HOVER_RING_RADIUS,
        egui::Stroke::new(HOVER_RING_WIDTH, ring_color),
    );

    let mut label = format!("E: {:.1} m  N: {:.1} m", pt.east_m, pt.north_m);
    if let (Some((val, _)), Some(spec)) = (pt.color, color_spec) {
        let unit = ctx.resolve_unit(&spec.signal).unwrap_or("");
        if unit.is_empty() {
            label.push_str(&format!("\n{}: {val:.2}", spec.signal.as_str()));
        } else {
            label.push_str(&format!("\n{}: {val:.2} {unit}", spec.signal.as_str()));
        }
    }

    let galley = painter.layout_no_wrap(label, egui::FontId::monospace(10.0), palette.axis_text);
    let pad = egui::vec2(6.0, 4.0);
    let rect = egui::Rect::from_min_size(
        frame.left_top() + egui::vec2(8.0, 8.0),
        galley.size() + pad * 2.0,
    );
    if rect.right() <= frame.right() && rect.bottom() <= frame.bottom() {
        painter.rect(
            rect,
            4.0,
            palette.panel_bg.gamma_multiply(HOVER_BADGE_BG_ALPHA),
            egui::Stroke::new(1.0_f32, palette.grid_line),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.min + pad, galley, palette.axis_text);
    }
}

fn draw_playhead_marker(
    ui: &egui::Ui,
    transform: &egui_plot::PlotTransform,
    points: &[filter::TrackPoint],
    ctx: &pane::PaneContext<'_>,
) {
    let Some(play_idx) = points
        .partition_point(|pt| pt.utc_ms <= ctx.timeline.playhead_utc_ms)
        .checked_sub(1)
    else {
        return;
    };

    let pt = points[play_idx];
    let painter = ui.painter_at(*transform.frame());
    let head = transform.position_from_point(&egui_plot::PlotPoint::new(pt.east_m, pt.north_m));
    panes::draw_playhead_bullseye(&painter, head, ctx.theme.palette().playhead);
}

#[cfg(test)]
mod tests;
