mod filter;

use crate::{action, pane, panes, ui};
use std::fmt;

const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;
const GPS_LAT_CANONICAL: &str = "gps.lat";
const GPS_LON_CANONICAL: &str = "gps.lon";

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

#[derive(Default)]
pub struct GpsPlotState {
    picker: ui::signal_picker::SignalPicker,
}

impl fmt::Debug for GpsPlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpsPlotState").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GpsPlot {
    pub color: Option<action::ChannelSpec>,
    #[serde(default)]
    pub outlier_radius: OutlierRadius,
    #[serde(default)]
    pub lod_window: LodWindow,
}

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    state: &mut GpsPlotState,
    ctx: &mut pane::PaneContext<'_>,
) {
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
        .map(|spec| ctx.query_signal(&spec.signal, lod));

    let queried = [Some(&lat_res), Some(&lon_res), color_res.as_ref()];
    show_header(ui, tile_id, config, &queried, state, ctx);
    ui.separator();
    show_plot(
        ui,
        tile_id,
        config,
        &lat_res,
        &lon_res,
        color_res.as_ref(),
        ctx,
    );
}

fn show_header(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    queried: &[Option<&daqcore::query::QueryResult>],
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
                ) {
                    ctx.pending_actions.push(action::Action::SetGpsColor {
                        pane_id: tile_id,
                        channel: Some(spec),
                    });
                }

                show_options_menu(ui, tile_id, config, ctx);
                ctx.show_tile_load_status(ui, queried.iter().flatten().copied());
            });
        });
}

fn show_options_menu(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    config: &GpsPlot,
    ctx: &mut pane::PaneContext<'_>,
) {
    egui::containers::menu::MenuButton::new("…")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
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
    lat_res: &daqcore::query::QueryResult,
    lon_res: &daqcore::query::QueryResult,
    color_res: Option<&daqcore::query::QueryResult>,
    ctx: &pane::PaneContext<'_>,
) {
    let (points, color_range) = match (lat_res.series.as_ref(), lon_res.series.as_ref()) {
        (Some(lat), Some(lon)) => filter::build_track(
            lat,
            lon,
            color_res.and_then(|res| res.series.as_ref()),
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
            ui.visuals_mut().override_text_color =
                Some(palette.muted_text.gamma_multiply(PLOT_GRID_TEXT_ALPHA));

            egui_plot::Plot::new(("gps_plot", tile_id))
                .x_axis_label("East [m]")
                .y_axis_label("North [m]")
                .data_aspect(1.0)
                .auto_bounds(egui::Vec2b::TRUE)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .allow_double_click_reset(false)
                .show_axes([true, true])
                .show_grid([true, true])
                .show_x(!blocked)
                .show_y(!blocked)
                .show(ui, |plot_ui| {
                    for line in polylines {
                        plot_ui.line(
                            egui_plot::Line::new("", line.points)
                                .color(line.color)
                                .width(line.width)
                                .allow_hover(false),
                        );
                    }
                })
        })
        .inner;

    let frame = *plot_response.transform.frame();
    draw_playhead_marker(ui, &plot_response.transform, &points, ctx);
    if let (Some(color_spec), Some((min_v, max_v))) = (config.color.as_ref(), color_range) {
        let unit = ctx.resolve_unit(&color_spec.signal).unwrap_or("");
        panes::color_scale::draw_colorbar(ui, frame, min_v, max_v, unit, palette);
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
