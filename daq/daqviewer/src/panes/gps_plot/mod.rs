mod filter;

use crate::{action, pane, panes, ui};
use std::fmt;

const PLOT_GRID_TEXT_ALPHA: f32 = 0.72;
const GPS_LAT_CANONICAL: &str = "gps.lat";
const GPS_LON_CANONICAL: &str = "gps.lon";

#[derive(Default)]
pub struct GpsPlotState {
    picker: ui::signal_picker::SignalPicker,
}

impl fmt::Debug for GpsPlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpsPlotState").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GpsPlot {
    pub color: Option<action::ChannelSpec>,
    #[serde(default = "default_max_distance_m")]
    pub max_distance_m: u32,
    #[serde(default = "default_full_res_threshold_secs")]
    pub full_res_threshold_secs: u32,
    #[serde(default = "default_overview_10hz_threshold_secs")]
    pub overview_10hz_threshold_secs: u32,
}

impl GpsPlot {
    pub fn clamp_options(
        max_distance_m: u32,
        full_res_threshold_secs: u32,
        overview_10hz_threshold_secs: u32,
    ) -> (u32, u32, u32) {
        let max_distance_m =
            max_distance_m.clamp(filter::MIN_MAX_DISTANCE_M, filter::MAX_MAX_DISTANCE_M);
        let full_res = full_res_threshold_secs.clamp(
            filter::MIN_LOD_THRESHOLD_SECS,
            filter::MAX_LOD_THRESHOLD_SECS,
        );
        let ten_hz = overview_10hz_threshold_secs.clamp(full_res, filter::MAX_LOD_THRESHOLD_SECS);
        (max_distance_m, full_res, ten_hz)
    }
}

impl Default for GpsPlot {
    fn default() -> Self {
        Self {
            color: None,
            max_distance_m: default_max_distance_m(),
            full_res_threshold_secs: default_full_res_threshold_secs(),
            overview_10hz_threshold_secs: default_overview_10hz_threshold_secs(),
        }
    }
}

fn default_max_distance_m() -> u32 {
    filter::DEFAULT_MAX_DISTANCE_M
}

fn default_full_res_threshold_secs() -> u32 {
    filter::DEFAULT_FULL_RES_THRESHOLD_SECS
}

fn default_overview_10hz_threshold_secs() -> u32 {
    filter::DEFAULT_OVERVIEW_10HZ_THRESHOLD_SECS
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
        config.full_res_threshold_secs,
        config.overview_10hz_threshold_secs,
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
            let mut max_distance_m = config.max_distance_m;
            let mut full_res_secs = config.full_res_threshold_secs;
            let mut ten_hz_secs = config.overview_10hz_threshold_secs;

            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Outlier Radius:");
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut max_distance_m)
                            .range(filter::MIN_MAX_DISTANCE_M..=filter::MAX_MAX_DISTANCE_M)
                            .speed(10.0)
                            .suffix(" m"),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label("Full-Res LOD:");
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut full_res_secs)
                            .range(filter::MIN_LOD_THRESHOLD_SECS..=filter::MAX_LOD_THRESHOLD_SECS)
                            .speed(5.0)
                            .suffix(" s"),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label("10 Hz LOD:");
                let min_10hz = full_res_secs.max(filter::MIN_LOD_THRESHOLD_SECS);
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut ten_hz_secs)
                            .range(min_10hz..=filter::MAX_LOD_THRESHOLD_SECS)
                            .speed(10.0)
                            .suffix(" s"),
                    )
                    .changed();
            });

            if changed {
                ctx.pending_actions.push(action::Action::SetGpsOptions {
                    pane_id: tile_id,
                    max_distance_m,
                    full_res_threshold_secs: full_res_secs,
                    overview_10hz_threshold_secs: ten_hz_secs.max(full_res_secs),
                });
            }

            if config.color.is_some() && ui.button("Clear Color").clicked() {
                ctx.pending_actions.push(action::Action::SetGpsColor {
                    pane_id: tile_id,
                    channel: None,
                });
                ui.close();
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
    let track = match (lat_res.series.as_ref(), lon_res.series.as_ref()) {
        (Some(lat), Some(lon)) => filter::build_track(
            lat,
            lon,
            color_res.and_then(|res| res.series.as_ref()),
            config.max_distance_m,
        ),
        _ => filter::GpsTrack::default(),
    };

    if track.points.is_empty() {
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
        &track.points,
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
    draw_playhead_marker(ui, &plot_response.transform, &track.points, ctx);
    if let (Some(color_spec), Some((min_v, max_v))) = (config.color.as_ref(), track.color_range) {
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
    let Some(play_idx) = filter::point_at_or_before(points, ctx.timeline.playhead_utc_ms) else {
        return;
    };

    let pt = points[play_idx];
    let frame = *transform.frame();
    let painter = ui.painter_at(frame);
    let head = transform.position_from_point(&egui_plot::PlotPoint::new(pt.east_m, pt.north_m));
    let playhead_color = ctx.theme.palette().playhead;

    painter.circle_filled(head, 5.6_f32, playhead_color);
    painter.circle_stroke(
        head,
        6.2_f32,
        egui::Stroke::new(1.8_f32, egui::Color32::BLACK),
    );
    painter.circle_stroke(
        head,
        7.6_f32,
        egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
    );
}
