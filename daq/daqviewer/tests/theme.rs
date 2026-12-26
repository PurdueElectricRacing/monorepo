use std::num;

fn new_viewer() -> daqviewer::model::ViewerModel {
    daqviewer::model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    )
}

fn run_frame(ctx: &egui::Context, viewer: &mut daqviewer::model::ViewerModel) {
    let mut host = daqviewer::host::NoopPaneHost;
    let mut effects = Vec::new();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        viewer.show(ctx, &mut host, &mut effects);
    });
}

fn relative_luminance(color: egui::Color32) -> f64 {
    let channel = |byte: u8| {
        let s = f64::from(byte) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn light_theme_is_default_and_switches_at_runtime() {
    let ctx = egui::Context::default();
    let mut viewer = new_viewer();
    let mut effects = Vec::new();

    assert_eq!(viewer.theme, daqviewer::action::ThemeKind::Light);
    run_frame(&ctx, &mut viewer);
    assert!(!ctx.style().visuals.dark_mode);
    assert_eq!(
        ctx.style().visuals.panel_fill,
        daqviewer::ui::theme::ThemePalette::LIGHT.panel_bg
    );

    viewer.apply(
        daqviewer::action::Action::SetTheme(daqviewer::action::ThemeKind::Dark),
        &mut effects,
    );
    run_frame(&ctx, &mut viewer);
    assert!(ctx.style().visuals.dark_mode);
    assert_eq!(
        ctx.style().visuals.panel_fill,
        daqviewer::ui::theme::ThemePalette::DARK.panel_bg
    );

    viewer.apply(
        daqviewer::action::Action::SetTheme(daqviewer::action::ThemeKind::Light),
        &mut effects,
    );
    run_frame(&ctx, &mut viewer);
    assert!(!ctx.style().visuals.dark_mode);
}

#[test]
fn theme_switch_does_not_record_undo() {
    let mut viewer = new_viewer();
    let mut effects = Vec::new();

    viewer.apply(
        daqviewer::action::Action::SetTheme(daqviewer::action::ThemeKind::Dark),
        &mut effects,
    );
    assert!(!viewer.undo.can_undo());
}

#[test]
fn playhead_and_annotations_contrast_with_plot_background() {
    // Guard against invisible cursors or annotations on either theme.
    for theme in [
        daqviewer::action::ThemeKind::Light,
        daqviewer::action::ThemeKind::Dark,
    ] {
        let palette = daqviewer::ui::theme::ThemePalette::for_theme(theme);
        assert!(contrast_ratio(palette.playhead, palette.plot_bg) >= 4.5);
        assert!(contrast_ratio(palette.annotation_marker, palette.plot_bg) >= 4.5);
        assert!(contrast_ratio(palette.axis_text, palette.plot_bg) >= 7.0);
    }
}

#[test]
fn trace_color_wraps_around_palette() {
    for theme in [
        daqviewer::action::ThemeKind::Light,
        daqviewer::action::ThemeKind::Dark,
    ] {
        let palette = daqviewer::ui::theme::ThemePalette::for_theme(theme);
        assert_eq!(
            palette.trace_color(0),
            palette.trace_color(palette.traces.len())
        );
        assert_eq!(
            palette.trace_color(3),
            palette.trace_color(palette.traces.len() + 3)
        );
    }
}
