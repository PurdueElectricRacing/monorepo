/// Extension point for host-specific panes that cannot run in portable contexts.
/// (Example: daqapp bootloader/HIL/SendUI)
pub trait CustomPaneHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, kind: &str, id: &str);
}

/// Fallback for targets without custom panes (ex: daqweb).
#[derive(Debug, Default)]
pub struct NoopPaneHost;

impl CustomPaneHost for NoopPaneHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, kind: &str, id: &str) {
        ui.label(format!("Unsupported custom pane: {kind} ({id})"));
    }
}
