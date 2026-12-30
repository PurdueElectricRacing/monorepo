use crate::{action, app, assets, settings, util, widget_constructor};
use std::path;

pub fn select_database(app: &mut app::DAQApp) {
    let mut dialog = rfd::FileDialog::new().add_filter("SuperDBC JSON", &["json"]);
    if let Some(dir) = settings::database_dir() {
        dialog = dialog.set_directory(dir);
    }
    if let Some(path) = dialog.pick_file() {
        let preferred = app.database.as_ref().map(|selection| selection.selection);
        app.request_database(&path, preferred);
    }
}

pub fn show(app: &mut app::DAQApp, ui: &mut eframe::egui::Ui) {
    let mut is_open = app.is_sidebar_open;
    eframe::egui::Panel::left("left_sidebar")
        .resizable(true)
        .show_collapsible(ui, &mut is_open, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    eframe::egui::Image::from_bytes(assets::PER_LOGO_PATH, assets::PER_LOGO_BYTES)
                        .show_loading_spinner(true)
                        .corner_radius(5),
                );
                ui.heading("Side bar");
            });
            ui.separator();

            let theme_label = format!("🎨 Theme: {}", app.theme_selection.get_name());

            if ui.button(theme_label).clicked() {
                app.toggle_theme(ui.ctx());
                app.save_settings();
            }

            ui.separator();

            if ui.button("Add CAN Viewer Table").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::ViewerTable,
                ));
            }

            if ui.button("Add CAN Viewer List").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::ViewerList,
                ));
            }

            if ui.button("Add Scope").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::ScopeEmpty,
                ));
            }

            if ui.button("Add Bootloader").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::Bootloader,
                ));
            }

            if ui.button("Add Log Parser").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::LogParser,
                ));
            }

            if ui.button("Add Message Sender").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::SendUi,
                ));
            }

            if ui.button("Add Bus Load").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::BusLoad,
                ));
            }

            if ui.button("Add Battery Voltage").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::BatteryVoltage,
                ));
            }

            if ui.button("Add Battery Temps").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::BatteryTemps,
                ));
            }

            if ui.button("Add G-G Plot").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::GgPlot,
                ));
            }

            if ui.button("Add GPS Plot").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::GpsPlot,
                ));
            }

            if ui.button("Add Dynamics").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::Dynamics,
                ));
            }

            if ui.button("Add Jitter").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::Jitter,
                ));
            }

            if ui.button("Add HIL").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::Hil,
                ));
            }

            if ui.button("Add Diagnostics").clicked() {
                app.action_queue.push(action::AppAction::SpawnWidget(
                    widget_constructor::WidgetConstructor::Diagnostics,
                ));
            }

            ui.separator();
            ui.heading("Connection Settings");

            ui.horizontal(|ui| {
                ui.label("CAN Speed:");
                let speed_options = daqlive::connection::CanBusSpeed::options();
                let selected_speed = app.can_bus_speed;
                eframe::egui::ComboBox::from_id_salt("can_speed_combo")
                    .selected_text(selected_speed.display_name())
                    .show_ui(ui, |ui| {
                        for speed in speed_options {
                            if ui
                                .selectable_value(
                                    &mut app.can_bus_speed,
                                    speed,
                                    speed.display_name(),
                                )
                                .changed()
                            {
                                app.serial_ports = util::get_available_serial_ports();
                                app.save_settings();
                            }
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label("UDP Port:");
                if ui
                    .add(eframe::egui::DragValue::new(&mut app.udp_port).range(1..=65535))
                    .changed()
                {
                    app.save_settings();
                }
            });

            ui.horizontal(|ui| {
                let selected_text = match &app.selected_source {
                    Some(daqlive::connection::ConnectionSource::Serial(path, speed)) => {
                        format!("Serial: {} ({})", path, speed.display_name())
                    }
                    Some(connection_source) => connection_source.display_name(),
                    None => "Select Source".to_string(),
                };

                eframe::egui::ComboBox::from_label("Source")
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        ui.label("Serial Ports");
                        let ports: Vec<_> = app
                            .serial_ports
                            .iter()
                            .map(|p| p.port_name.clone())
                            .collect();
                        for port_name in ports {
                            let source = daqlive::connection::ConnectionSource::Serial(
                                port_name.clone(),
                                app.can_bus_speed,
                            );
                            if ui
                                .selectable_value(
                                    &mut app.selected_source,
                                    Some(source.clone()),
                                    format!("{} ({})", port_name, app.can_bus_speed.display_name()),
                                )
                                .changed()
                            {
                                app.connect_can();
                                app.save_settings();
                            }
                        }
                        ui.separator();
                        ui.label("CANnector");
                        if app.cannector_available
                            && ui
                                .selectable_value(
                                    &mut app.selected_source,
                                    Some(daqlive::connection::ConnectionSource::Cannector),
                                    "CANnector (USB)",
                                )
                                .changed()
                        {
                            app.connect_can();
                            app.save_settings();
                        }
                        ui.separator();
                        ui.label("Network");
                        let udp_source = daqlive::connection::ConnectionSource::Udp(app.udp_port);
                        if ui
                            .selectable_value(
                                &mut app.selected_source,
                                Some(udp_source.clone()),
                                format!("UDP ({})", app.udp_port),
                            )
                            .changed()
                        {
                            app.connect_can();
                            app.save_settings();
                        }
                        ui.separator();
                        ui.label("Simulated");
                        let sim_sources = [
                            (true, "Simulated (connected)"),
                            (false, "Simulated (disconnected)"),
                        ];

                        for (connected, label) in sim_sources {
                            let sim_source =
                                daqlive::connection::ConnectionSource::Simulated(connected);

                            if ui
                                .selectable_value(
                                    &mut app.selected_source,
                                    Some(sim_source.clone()),
                                    label,
                                )
                                .changed()
                            {
                                app.connect_can();
                                app.save_settings();
                            }
                        }
                        ui.separator();
                        ui.label("Development");
                        let loopback_source = daqlive::connection::ConnectionSource::Loopback;
                        if ui
                            .selectable_value(
                                &mut app.selected_source,
                                Some(loopback_source),
                                "Loopback",
                            )
                            .changed()
                        {
                            app.connect_can();
                            app.save_settings();
                        }
                    });

                if ui.button("🔄").clicked() {
                    app.serial_ports = util::get_available_serial_ports();
                    app.cannector_available = util::is_cannector_available();
                }
            });

            ui.horizontal(|ui| {
                // Connection status indicator
                let (status_icon, status_color) = match &app.connection_status {
                    app::ConnectionStatus::Disconnected => {
                        ("⚪ Disconnected".to_string(), eframe::egui::Color32::GRAY)
                    }
                    app::ConnectionStatus::Connected => {
                        ("🟢 Connected".to_string(), eframe::egui::Color32::GREEN)
                    }
                    app::ConnectionStatus::Error(e) => {
                        (format!("🔴 Error: {}", e), eframe::egui::Color32::RED)
                    }
                };
                ui.label(eframe::egui::RichText::new(status_icon).color(status_color));
            });

            ui.add_enabled_ui(!app.selection_pending(), |ui| {
                show_database_controls(ui, app);
            });
            if app.selection_pending() {
                ui.label("Applying database selection…");
            }
            if let Some(error) = &app.diagnostic {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }

            ui.horizontal(|ui| {
                if ui.button("Select Log Folder").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    let command =
                        daqlive::can_thread::CanThreadCommand::UpdateLogFolder(path.clone());

                    if let Err(error) = app.ui_to_can_tx.send(command) {
                        log::error!("Failed to send log folder update: {error}");
                        app.diagnostic = Some(error.to_string());
                        return;
                    }

                    app.log_folder = Some(path);
                    app.save_settings();
                }

                let log_display = app
                    .log_folder
                    .clone()
                    .unwrap_or_else(|| path::PathBuf::from(settings::DEFAULT_LOG_FOLDER));

                ui.label(log_display.display().to_string());
            });

            ui.separator();

            if ui.button("Reload formatter").clicked() {
                app.value_formatter = app::load_formatter();
            }
        });
    app.is_sidebar_open = is_open;
}

fn show_database_controls(ui: &mut eframe::egui::Ui, app: &mut app::DAQApp) {
    if ui.button("📁 Select SuperDBC").clicked() {
        select_database(app);
    }
    let Some(selection) = &app.database else {
        ui.label("SuperDBC: None selected");
        return;
    };
    if let Some(source) = selection.source() {
        ui.label(
            source
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
    }
    let mut current_selection = selection.selection;
    let multi_bus_allowed = app.supports_multi_bus();
    eframe::egui::ComboBox::from_label("CAN Bus")
        .selected_text(current_selection.display_name(&selection.database))
        .show_ui(ui, |ui| {
            show_bus_options(
                ui,
                &selection.database,
                multi_bus_allowed,
                &mut current_selection,
            );
        });
    if current_selection != selection.selection {
        app.request_bus_selection(current_selection);
    }
}

fn show_bus_options(
    ui: &mut eframe::egui::Ui,
    database: &daqcore::superdbc::database::Database,
    multi_bus_allowed: bool,
    current_selection: &mut daqlive::can_thread::BusSelection,
) {
    let presets = [
        daqlive::can_thread::BusSelection::Vehicle,
        daqlive::can_thread::BusSelection::Charger,
    ];
    for preset in presets {
        let supported = multi_bus_allowed && preset.resolve_buses(database).is_some();
        ui.add_enabled_ui(supported, |ui| {
            ui.selectable_value(current_selection, preset, preset.display_name(database));
        });
    }
    ui.separator();
    for bus in database.buses() {
        let single = daqlive::can_thread::BusSelection::Single(bus.bus_id());
        ui.selectable_value(current_selection, single, single.display_name(database));
    }
}
