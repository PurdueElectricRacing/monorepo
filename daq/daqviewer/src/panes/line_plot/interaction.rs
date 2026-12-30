use crate::{action, model, pane, panes, ui};
use std::collections::HashSet;

const DRAG_THRESHOLD_PX: f32 = 5.0;
const PLAYHEAD_HIT_PX: f32 = 7.5;
const MIN_ZOOM_SPAN_MS: i64 = 10;
const WHEEL_ZOOM_SENSITIVITY: f64 = 0.004;
const ZOOM_PREVIEW_FILL_ALPHA: f32 = 0.14;
const STATS_CARD_BG_ALPHA: f32 = 0.92;

enum Gesture {
    SelectStats {
        origin: egui::Pos2,
        start_ms: i64,
        end_ms: i64,
    },
    ZoomRange {
        origin: egui::Pos2,
        start_ms: i64,
        end_ms: i64,
    },
    Pan {
        previous: egui::Pos2,
        recorded_undo: bool,
    },
    ScrubPlayhead,
}

#[derive(Default)]
pub struct InteractionState {
    gesture: Option<Gesture>,
    pub selection: Option<(i64, i64)>,
}

pub struct SectionStats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub delta: f64,
}

struct PlotInput {
    pointer: Option<egui::Pos2>,
    left_pressed: bool,
    left_released: bool,
    left_down: bool,
    right_pressed: bool,
    right_released: bool,
    right_down: bool,
    mid_pressed: bool,
    mid_released: bool,
    mid_down: bool,
    cancel: bool,
    scroll: egui::Vec2,
    zoom_delta: f32,
}

impl PlotInput {
    fn read(ctx: &egui::Context) -> Self {
        ctx.input(|input| Self {
            pointer: input.pointer.interact_pos(),
            left_pressed: input.pointer.button_pressed(egui::PointerButton::Primary),
            left_released: input.pointer.button_released(egui::PointerButton::Primary),
            left_down: input.pointer.button_down(egui::PointerButton::Primary),
            right_pressed: input.pointer.button_pressed(egui::PointerButton::Secondary),
            right_released: input
                .pointer
                .button_released(egui::PointerButton::Secondary),
            right_down: input.pointer.button_down(egui::PointerButton::Secondary),
            mid_pressed: input.pointer.button_pressed(egui::PointerButton::Middle),
            mid_released: input.pointer.button_released(egui::PointerButton::Middle),
            mid_down: input.pointer.button_down(egui::PointerButton::Middle),
            cancel: input.key_pressed(egui::Key::Escape),
            scroll: input.raw_scroll_delta,
            zoom_delta: input.zoom_delta(),
        })
    }

    fn gesture_ended(&self, gesture: &Gesture) -> bool {
        match gesture {
            Gesture::SelectStats { .. } | Gesture::ScrubPlayhead => {
                self.left_released || !self.left_down
            }
            Gesture::ZoomRange { .. } => self.right_released || !self.right_down,
            Gesture::Pan { .. } => self.mid_released || !self.mid_down,
        }
    }
}

struct GestureContext<'a> {
    domain: panes::line_plot::AxisDomain,
    timeline: &'a model::TimelineViewport,
    bounds: (i64, i64),
    span_ms: i64,
    span_s: f64,
}

impl<'a> GestureContext<'a> {
    fn time_at(&self, plot_ui: &egui_plot::PlotUi<'_>, pos: egui::Pos2) -> i64 {
        let x = plot_ui.plot_from_screen(pos).x.clamp(0.0, self.span_s);
        self.domain
            .unproject_x(x)
            .clamp(self.timeline.start_utc_ms, self.timeline.end_utc_ms)
    }

    fn pause_if_playing(&self, pending_actions: &mut Vec<action::Action>) {
        if self.timeline.playing {
            pending_actions.push(action::Action::SetPlaying(false));
        }
    }

    fn emit_pan(
        &self,
        delta_ms: i64,
        record_undo: bool,
        pending_actions: &mut Vec<action::Action>,
    ) -> bool {
        if delta_ms == 0 {
            return false;
        }
        let (start_utc_ms, end_utc_ms) = model::TimelineViewport::panned_range(
            (self.timeline.start_utc_ms, self.timeline.end_utc_ms),
            delta_ms,
            self.bounds,
        );
        if start_utc_ms == self.timeline.start_utc_ms && end_utc_ms == self.timeline.end_utc_ms {
            return false;
        }
        pending_actions.push(if record_undo {
            action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            }
        } else {
            action::Action::PreviewViewport {
                start_utc_ms,
                end_utc_ms,
            }
        });
        true
    }

    fn emit_zoom(&self, anchor_ms: i64, scale: f64, pending_actions: &mut Vec<action::Action>) {
        let (start_utc_ms, end_utc_ms) = model::TimelineViewport::zoomed_range(
            (self.timeline.start_utc_ms, self.timeline.end_utc_ms),
            anchor_ms,
            scale,
            MIN_ZOOM_SPAN_MS,
            self.bounds,
        );
        if start_utc_ms != self.timeline.start_utc_ms || end_utc_ms != self.timeline.end_utc_ms {
            pending_actions.push(action::Action::SetViewport {
                start_utc_ms,
                end_utc_ms,
            });
        }
    }
}

pub fn handle_plot_input(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    state: &mut InteractionState,
    domain: panes::line_plot::AxisDomain,
    timeline: &model::TimelineViewport,
    partitions: &[daqcore::query::PartitionDescriptor],
    palette: &ui::theme::Palette,
    pending_actions: &mut Vec<action::Action>,
) {
    let span_ms = timeline.end_utc_ms.saturating_sub(timeline.start_utc_ms);
    if span_ms <= 0 {
        state.gesture = None;
        return;
    }

    let gctx = GestureContext {
        domain,
        timeline,
        bounds: timeline.union_bounds(
            partitions
                .iter()
                .map(|part| (part.start_utc_ms, part.end_utc_ms)),
        ),
        span_ms,
        span_s: span_ms as f64 / 1_000.0,
    };

    if ui::overlay::blocks_canvas_input(plot_ui.ctx()) {
        state.gesture = None;
        draw_selection_band(plot_ui, &gctx, state.selection, palette);
        return;
    }

    let input = PlotInput::read(plot_ui.ctx());
    if input.cancel {
        state.gesture = None;
        state.selection = None;
    }

    let frame = *plot_ui.transform().frame();
    if !input.cancel
        && state.gesture.is_none()
        && plot_ui.response().contains_pointer()
        && let Some(pos) = input.pointer.filter(|pos| frame.contains(*pos))
    {
        begin_gesture(plot_ui, state, &input, &gctx, pos, pending_actions);
    }

    if let Some(pos) = input.pointer {
        update_gesture(plot_ui, state, &input, &gctx, pos, pending_actions);
    }

    if let Some(Gesture::ZoomRange {
        origin,
        start_ms,
        end_ms,
    }) = state.gesture.as_ref()
        && input.right_down
        && input
            .pointer
            .is_some_and(|pos| (pos.x - origin.x).abs() >= DRAG_THRESHOLD_PX)
    {
        draw_zoom_preview(plot_ui, &gctx, *start_ms, *end_ms, palette);
    }

    if state
        .gesture
        .as_ref()
        .is_some_and(|gesture| input.gesture_ended(gesture))
    {
        state.gesture = None;
    }

    if state.gesture.is_none() && plot_ui.response().hovered() {
        handle_scroll_zoom(plot_ui, &input, &gctx, pending_actions);
    }

    draw_selection_band(plot_ui, &gctx, state.selection, palette);
}

fn begin_gesture(
    plot_ui: &egui_plot::PlotUi<'_>,
    state: &mut InteractionState,
    input: &PlotInput,
    gctx: &GestureContext<'_>,
    pos: egui::Pos2,
    pending_actions: &mut Vec<action::Action>,
) {
    let frame = *plot_ui.transform().frame();
    let time_ms = gctx.time_at(plot_ui, pos);

    if input.mid_pressed {
        gctx.pause_if_playing(pending_actions);
        state.gesture = Some(Gesture::Pan {
            previous: pos,
            recorded_undo: false,
        });
    } else if input.right_pressed {
        gctx.pause_if_playing(pending_actions);
        state.gesture = Some(Gesture::ZoomRange {
            origin: pos,
            start_ms: time_ms,
            end_ms: time_ms,
        });
    } else if input.left_pressed {
        gctx.pause_if_playing(pending_actions);
        let playhead_x = gctx
            .domain
            .project_ms(gctx.timeline.playhead_utc_ms)
            .clamp(0.0, gctx.span_s);
        let playhead_px = plot_ui
            .screen_from_plot(egui_plot::PlotPoint::new(playhead_x, 0.0))
            .x
            .clamp(frame.left() + 1.5, frame.right() - 1.5);
        if (playhead_px - pos.x).abs() <= PLAYHEAD_HIT_PX {
            state.selection = None;
            pending_actions.push(action::Action::SetPlayhead(time_ms));
            state.gesture = Some(Gesture::ScrubPlayhead);
        } else {
            state.gesture = Some(Gesture::SelectStats {
                origin: pos,
                start_ms: time_ms,
                end_ms: time_ms,
            });
        }
    }
}

fn update_gesture(
    plot_ui: &egui_plot::PlotUi<'_>,
    state: &mut InteractionState,
    input: &PlotInput,
    gctx: &GestureContext<'_>,
    pos: egui::Pos2,
    pending_actions: &mut Vec<action::Action>,
) {
    let Some(gesture) = state.gesture.as_mut() else {
        return;
    };
    match gesture {
        Gesture::ScrubPlayhead => {
            if input.left_down || input.left_released {
                state.selection = None;
                pending_actions.push(action::Action::SetPlayhead(gctx.time_at(plot_ui, pos)));
            }
        }
        Gesture::SelectStats {
            origin,
            start_ms,
            end_ms,
        } => {
            *end_ms = gctx.time_at(plot_ui, pos);
            let dragged = (pos.x - origin.x).abs() >= DRAG_THRESHOLD_PX;
            if dragged {
                state.selection = Some(((*start_ms).min(*end_ms), (*start_ms).max(*end_ms)));
            }
            if input.left_released && !dragged {
                state.selection = None;
                pending_actions.push(action::Action::SetPlayhead(*end_ms));
            }
        }
        Gesture::ZoomRange {
            origin,
            start_ms,
            end_ms,
        } => {
            *end_ms = gctx.time_at(plot_ui, pos);
            if input.right_released && (pos.x - origin.x).abs() >= DRAG_THRESHOLD_PX {
                state.selection = None;
                let lo = (*start_ms).min(*end_ms);
                let hi = (*start_ms).max(*end_ms);
                if hi.saturating_sub(lo) >= MIN_ZOOM_SPAN_MS {
                    pending_actions.push(action::Action::SetViewport {
                        start_utc_ms: lo,
                        end_utc_ms: hi,
                    });
                }
            }
        }
        Gesture::Pan {
            previous,
            recorded_undo,
        } => {
            if input.mid_down || input.mid_released {
                let delta_ms = gctx
                    .time_at(plot_ui, *previous)
                    .saturating_sub(gctx.time_at(plot_ui, pos));
                if delta_ms != 0 {
                    if gctx.emit_pan(delta_ms, !*recorded_undo, pending_actions) {
                        *recorded_undo = true;
                    }
                    *previous = pos;
                }
            }
        }
    }
}

fn handle_scroll_zoom(
    plot_ui: &egui_plot::PlotUi<'_>,
    input: &PlotInput,
    gctx: &GestureContext<'_>,
    pending_actions: &mut Vec<action::Action>,
) {
    let anchor_ms = plot_ui
        .pointer_coordinate()
        .map(|pt| {
            gctx.domain
                .unproject_x(pt.x.clamp(0.0, gctx.span_s))
                .clamp(gctx.timeline.start_utc_ms, gctx.timeline.end_utc_ms)
        })
        .unwrap_or(gctx.timeline.playhead_utc_ms);

    let zoom_scale = if (input.zoom_delta - 1.0).abs() > 1e-3 {
        Some((1.0 / f64::from(input.zoom_delta)).clamp(0.25, 4.0))
    } else if input.scroll.y != 0.0 {
        Some((-f64::from(input.scroll.y) * WHEEL_ZOOM_SENSITIVITY).exp())
    } else {
        None
    };

    if let Some(scale) = zoom_scale {
        gctx.emit_zoom(anchor_ms, scale, pending_actions);
    } else if input.scroll.x.abs() > 0.5 {
        let width = plot_ui.transform().frame().width().max(1.0);
        let delta_ms =
            (-f64::from(input.scroll.x) / f64::from(width) * gctx.span_ms as f64).round() as i64;
        gctx.emit_pan(delta_ms, true, pending_actions);
    }
}

pub fn compute_section_stats(
    series: &daqcore::series::SignalSeries,
    start_ms: i64,
    end_ms: i64,
) -> Option<SectionStats> {
    let lo = start_ms.min(end_ms);
    let hi = start_ms.max(end_ms);

    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    let mut count = 0_usize;
    let mut first = None;
    let mut last = None;

    let mut push = |lo_v: f64, hi_v: f64, mean_v: f64| {
        min = min.min(lo_v);
        max = max.max(hi_v);
        sum += mean_v;
        count += 1;
        if first.is_none() {
            first = Some(mean_v);
        }
        last = Some(mean_v);
    };

    match series {
        daqcore::series::SignalSeries::Raw(samples) => {
            for sample in samples {
                if (lo..=hi).contains(&sample.utc_ms) && sample.value.is_finite() {
                    push(sample.value, sample.value, sample.value);
                }
            }
        }
        daqcore::series::SignalSeries::Envelope(buckets) => {
            for bucket in buckets {
                if (lo..=hi).contains(&bucket.bucket_utc_ms)
                    && bucket.min.is_finite()
                    && bucket.max.is_finite()
                    && bucket.mean.is_finite()
                {
                    push(bucket.min, bucket.max, bucket.mean);
                }
            }
        }
        daqcore::series::SignalSeries::Discrete(_) => return None,
    }

    if count == 0 {
        return None;
    }

    Some(SectionStats {
        min,
        max,
        mean: sum / count as f64,
        delta: last.unwrap_or(0.0) - first.unwrap_or(0.0),
    })
}

pub fn draw_selection_stats_overlay(
    ui: &mut egui::Ui,
    frame: egui::Rect,
    selection: (i64, i64),
    traces: &[action::ChannelSpec],
    queried: &[daqcore::query::QueryResult],
    hidden: &HashSet<daqcore::query::SignalRef>,
    ctx: &pane::PaneContext<'_>,
) {
    let (sel_start_ms, sel_end_ms) = selection;
    if sel_end_ms <= sel_start_ms {
        return;
    }
    let card_bounds = frame.shrink(8.0);
    if card_bounds.width() < 40.0 || card_bounds.height() < 24.0 {
        return;
    }

    let palette = ctx.theme.palette();
    let mut rows = Vec::new();
    for (idx, (trace, result)) in traces.iter().zip(queried).enumerate() {
        if hidden.contains(&trace.signal) {
            continue;
        }
        let Some(stats) = result
            .series
            .as_ref()
            .and_then(|series| compute_section_stats(series, sel_start_ms, sel_end_ms))
        else {
            continue;
        };
        let label = panes::line_plot::signal_ref_label(&trace.signal);
        let unit = panes::line_plot::axes::resolve_trace_unit(
            &trace.signal,
            ctx.timeline,
            ctx.partitions,
            &ctx.query_engine.superdbcs,
        )
        .unwrap_or("");
        let unit_suffix = if unit.is_empty() {
            String::new()
        } else {
            format!(" {unit}")
        };
        rows.push((
            palette.trace_color(idx),
            format!(
                "{label}: min {:.2} | max {:.2} | mean {:.2} | Δ {:+.2}{unit_suffix}",
                stats.min, stats.max, stats.mean, stats.delta
            ),
        ));
    }

    if rows.is_empty() {
        return;
    }

    let dt_s = (sel_end_ms - sel_start_ms) as f64 / 1_000.0;
    ui.scope_builder(egui::UiBuilder::new().max_rect(card_bounds), |ui| {
        ui.set_clip_rect(frame);
        egui::Frame::NONE
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .fill(palette.panel_bg.gamma_multiply(STATS_CARD_BG_ALPHA))
            .stroke(egui::Stroke::new(1.0_f32, palette.accent))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Selection Δt = {dt_s:.3} s  (Esc to clear)"))
                            .monospace()
                            .size(10.5)
                            .color(palette.axis_text),
                    )
                    .truncate(),
                );
                for (color, line) in rows {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(line)
                                .monospace()
                                .size(10.5)
                                .color(color),
                        )
                        .truncate(),
                    );
                }
            });
    });
}

fn draw_x_band(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    a: f64,
    b: f64,
    fill: egui::Color32,
    stroke: egui::Stroke,
) {
    let (lo, hi) = (a.min(b), a.max(b));
    if hi <= lo {
        return;
    }
    let bounds = plot_ui.plot_bounds();
    plot_ui.polygon(
        egui_plot::Polygon::new(
            "",
            vec![
                [lo, bounds.min()[1]],
                [lo, bounds.max()[1]],
                [hi, bounds.max()[1]],
                [hi, bounds.min()[1]],
            ],
        )
        .fill_color(fill)
        .stroke(stroke)
        .allow_hover(false),
    );
}

fn draw_selection_band(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    gctx: &GestureContext<'_>,
    selection: Option<(i64, i64)>,
    palette: &ui::theme::Palette,
) {
    let Some((start_ms, end_ms)) = selection else {
        return;
    };
    if end_ms <= start_ms {
        return;
    }
    let a = gctx.domain.project_ms(start_ms).clamp(0.0, gctx.span_s);
    let b = gctx.domain.project_ms(end_ms).clamp(0.0, gctx.span_s);
    draw_x_band(
        plot_ui,
        a,
        b,
        palette.selection_fill,
        egui::Stroke::new(1.2_f32, palette.accent),
    );
}

fn draw_zoom_preview(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    gctx: &GestureContext<'_>,
    start_ms: i64,
    end_ms: i64,
    palette: &ui::theme::Palette,
) {
    let frame = *plot_ui.transform().frame();
    let a = gctx.domain.project_ms(start_ms).clamp(0.0, gctx.span_s);
    let b = gctx.domain.project_ms(end_ms).clamp(0.0, gctx.span_s);
    draw_x_band(
        plot_ui,
        a,
        b,
        palette.accent.gamma_multiply(ZOOM_PREVIEW_FILL_ALPHA),
        egui::Stroke::new(1.0_f32, palette.accent),
    );

    let label_pos = plot_ui.plot_from_screen(egui::pos2(frame.center().x, frame.top() + 8.0));
    let label = format!(
        "Zoom Δt ({:.3} s)",
        end_ms.abs_diff(start_ms) as f64 / 1_000.0
    );
    plot_ui.text(
        egui_plot::Text::new(
            "",
            label_pos,
            egui::RichText::new(label).monospace().size(11.0),
        )
        .anchor(egui::Align2::CENTER_TOP)
        .color(palette.accent),
    );
}
