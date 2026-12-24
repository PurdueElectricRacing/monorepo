/// Extension point for host-specific panes that cannot run in portable contexts,
/// such as desktop hardware tools (bootloader, HIL, manual CAN TX).
pub trait CustomPaneHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, kind: &str, id: &str);
}

/// Fallback host for targets without custom panes (such as daqweb).
#[derive(Debug, Default)]
pub struct NoopPaneHost;

impl CustomPaneHost for NoopPaneHost {
    fn show_custom_pane(&mut self, ui: &mut egui::Ui, kind: &str, id: &str) {
        ui.label(format!("Unsupported custom pane: {kind} ({id})"));
    }
}
