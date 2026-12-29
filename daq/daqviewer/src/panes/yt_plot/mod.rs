use crate::{action, pane};

#[derive(Default, Debug)]
pub struct YtPlotState;

pub fn show(
    ui: &mut egui::Ui,
    tile_id: egui_tiles::TileId,
    traces: &[action::ChannelSpec],
    ctx: &mut pane::PaneContext<'_>,
) {
    let _state = ctx.yt_plot_states.entry(tile_id).or_default();
    ui.label(format!("Y-T Plot ({} traces)", traces.len()));
}
