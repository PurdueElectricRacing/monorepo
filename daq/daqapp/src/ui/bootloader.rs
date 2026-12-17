use crate::app;
use std::{
    collections::{HashMap, HashSet},
    path,
    sync::mpsc,
    time,
};

const CAPABILITY_TIMEOUT: time::Duration = time::Duration::from_secs(12);
const PROTOCOL_OBSERVATION_TIMEOUT: time::Duration = time::Duration::from_secs(5);

#[derive(Clone, Copy)]
struct TelemetryObservation {
    git_hash: Option<u32>,
    bootloadable: Option<bool>,
    last_seen: time::Instant,
}

#[derive(Default)]
struct TargetObservations {
    application: Option<TelemetryObservation>,
    bootloader: Option<TelemetryObservation>,
}

#[derive(Clone, Debug, PartialEq)]
enum BoardUpdateStatus {
    Idle,
    Pending,
    Uploading {
        phase: String,
        sent_bytes: usize,
        total_bytes: usize,
    },
    Completed,
    Failed(String),
    Cancelled,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CapabilityState {
    Available,
    NotBootloadable,
    NoRecentTelemetry,
}

pub struct Bootloader {
    pub title: String,
    manifest_path: Option<path::PathBuf>,
    package: Option<daqcore::firmware::protocol::FirmwarePackage>,
    status: String,
    running: bool,
    observations: HashMap<String, TargetObservations>,
    selected_targets: HashSet<String>,
    board_statuses: HashMap<String, BoardUpdateStatus>,
    run_board_names: Vec<String>,
    confirming_update: bool,
    package_error: Option<String>,
    /// Recently seen bootloader command IDs, keyed by (bus ID, CAN ID).
    protocol_observations: HashMap<(u8, u32), time::Instant>,
    /// SuperDBC bus name to bus ID, refreshed every frame from the selection.
    bus_ids: HashMap<String, u8>,
    active_bus_ids: HashSet<u8>,
}

impl Bootloader {
    pub fn new(instance_num: usize) -> Self {
        Self {
            title: format!("Bootloader #{}", instance_num),
            manifest_path: None,
            package: None,
            status: "Choose a package to begin".to_string(),
            running: false,
            observations: HashMap::new(),
            selected_targets: HashSet::new(),
            board_statuses: HashMap::new(),
            run_board_names: Vec::new(),
            confirming_update: false,
            package_error: None,
            protocol_observations: HashMap::new(),
            bus_ids: HashMap::new(),
            active_bus_ids: HashSet::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut eframe::egui::Ui,
        ui_to_can_tx: &mpsc::Sender<daqcore::can_thread::CanThreadCommand>,
        database: Option<&app::DatabaseSelection>,
    ) -> egui_tiles::UiResponse {
        ui.ctx().request_repaint_after(time::Duration::from_secs(1));
        self.bus_ids = database
            .map(|selection| {
                selection
                    .database
                    .buses()
                    .iter()
                    .map(|bus| (bus.name().to_owned(), bus.bus_id()))
                    .collect()
            })
            .unwrap_or_default();
        self.active_bus_ids = database
            .map(|selection| {
                selection
                    .active_buses()
                    .iter()
                    .map(|bus| bus.bus_id())
                    .collect()
            })
            .unwrap_or_default();

        eframe::egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading("Firmware updates");
                ui.label(
                    eframe::egui::RichText::new(
                        "Select responding targets for normal updates, or arm one target for manual recovery.",
                    )
                    .weak(),
                );
                ui.add_space(12.0);

                self.show_package_panel(ui);
                ui.add_space(12.0);

                if let Some(error) = &self.package_error {
                    status_banner(ui, error, ui.visuals().error_fg_color);
                    ui.add_space(12.0);
                }

                let Some(package) = &self.package else {
                    return;
                };

                let target_names: Vec<_> = package.images.iter().map(|image| image.name.clone()).collect();
                let now = time::Instant::now();

                let available_count = target_names.iter()
                    .filter(|name| self.capability_state(name, now) == CapabilityState::Available)
                    .count();
                let selected_names: Vec<_> = target_names.iter()
                    .filter(|name| self.selected_targets.contains(*name))
                    .cloned()
                    .collect();
                let protocol_matches = self.refresh_protocol_state(now);

                self.show_target_header(ui, &target_names, available_count, selected_names.len(), now);
                ui.add_space(6.0);
                self.show_targets(ui, &target_names, now);
                ui.add_space(12.0);

                if !self.running && !self.board_statuses.is_empty() {
                    let color = if self.status.starts_with("Update failed") {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().text_color()
                    };
                    status_banner(ui, &self.status, color);
                    ui.add_space(8.0);
                }

                if self.running {
                    self.show_run_summary(ui);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel update").clicked() {
                            if ui_to_can_tx
                                .send(daqcore::can_thread::CanThreadCommand::CancelFirmwareUpdate)
                                .is_ok()
                            {
                                self.status = "Cancelling update…".to_string();
                                self.package_error = None;
                            } else {
                                self.package_error = Some(
                                    "Could not request cancellation because the CAN worker is unavailable."
                                        .to_string(),
                                );
                            }
                        }
                        ui.label(
                            eframe::egui::RichText::new(
                                "Cancelling stops after the current protocol step; it cannot undo writes.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                } else if self.confirming_update {
                    self.show_update_confirmation(
                        ui,
                        ui_to_can_tx,
                        &target_names,
                        &selected_names,
                        &protocol_matches,
                        now,
                    );
                } else {
                    ui.horizontal(|ui| {
                        let upload = ui.add_enabled(
                            !selected_names.is_empty(),
                            eframe::egui::Button::new(format!(
                                "Review update ({})",
                                selected_names.len()
                            )),
                        );
                        if upload.clicked() {
                            self.confirming_update = true;
                            self.package_error = None;
                        }

                        if selected_names.is_empty() {
                            ui.label(
                                eframe::egui::RichText::new(
                                    "Select at least one target to continue.",
                                )
                                .small()
                                .weak(),
                            );
                        }
                    });
                }
            });

        egui_tiles::UiResponse::None
    }

    fn show_package_panel(&mut self, ui: &mut eframe::egui::Ui) {
        eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.strong("Firmware package");
                    if let (Some(path), Some(package)) = (&self.manifest_path, &self.package) {
                        let filename = path
                            .file_name()
                            .map(|name| name.to_string_lossy())
                            .unwrap_or_else(|| path.display().to_string().into());
                        ui.label(eframe::egui::RichText::new(filename).monospace())
                            .on_hover_text(path.display().to_string());
                        let total_bytes: usize =
                            package.images.iter().map(|image| image.bytes.len()).sum();
                        ui.label(
                            eframe::egui::RichText::new(format!(
                                "{} verified images • {}",
                                package.images.len(),
                                format_bytes(total_bytes)
                            ))
                            .small()
                            .weak(),
                        );
                    } else {
                        ui.label("Choose a manifest.json or firmware_*.tar.gz package.");
                        ui.label(
                            eframe::egui::RichText::new(
                                "DaqApp validates every image and checksum before enabling updates.",
                            )
                            .small()
                            .weak(),
                        );
                    }
                });
                ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                    let label = if self.package.is_some() {
                        "Change package"
                    } else {
                        "Choose package"
                    };

                    if ui.add_enabled(!self.running, eframe::egui::Button::new(label)).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Firmware package", &["json", "gz"])
                            .pick_file()
                    {
                        self.load_package(path);
                    }
                });
            });
        });
    }

    fn load_package(&mut self, path: path::PathBuf) {
        self.protocol_observations.clear();
        match daqcore::firmware::protocol::FirmwarePackage::load(path.clone()) {
            Ok(package) => {
                self.manifest_path = Some(path);
                self.package = Some(package);
                self.status = "Ready to update".to_string();
                self.package_error = None;
                self.selected_targets.clear();
                self.board_statuses.clear();
                self.run_board_names.clear();
                self.confirming_update = false;
            }
            Err(error) => {
                self.manifest_path = None;
                self.package = None;
                self.selected_targets.clear();
                self.board_statuses.clear();
                self.run_board_names.clear();
                self.confirming_update = false;
                self.package_error = Some(format!("Package could not be verified: {error}"));
            }
        }
    }

    fn show_target_header(
        &mut self,
        ui: &mut eframe::egui::Ui,
        target_names: &[String],
        available_count: usize,
        selected_count: usize,
        now: time::Instant,
    ) {
        ui.horizontal(|ui| {
            ui.strong("Targets");
            ui.label(
                eframe::egui::RichText::new(format!(
                    "{available_count} of {} available • {selected_count} selected",
                    target_names.len()
                ))
                .small()
                .weak(),
            );
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    if ui
                        .add_enabled(
                            !self.running && !self.selected_targets.is_empty(),
                            eframe::egui::Button::new("Clear"),
                        )
                        .clicked()
                    {
                        self.selected_targets.clear();
                        self.confirming_update = false;
                    }

                    if ui
                        .add_enabled(
                            !self.running && available_count > 0,
                            eframe::egui::Button::new("Select available"),
                        )
                        .clicked()
                    {
                        self.selected_targets = target_names
                            .iter()
                            .filter(|name| {
                                self.capability_state(name, now) == CapabilityState::Available
                            })
                            .cloned()
                            .collect();
                        self.confirming_update = false;
                    }
                },
            );
        });
    }

    fn show_targets(
        &mut self,
        ui: &mut eframe::egui::Ui,
        target_names: &[String],
        now: time::Instant,
    ) {
        eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
            eframe::egui::ScrollArea::horizontal().show(ui, |ui| {
                eframe::egui::Grid::new(eframe::egui::Id::new(("bootloader-targets", &self.title)))
                    .striped(true)
                    .num_columns(7)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        ui.strong("");
                        ui.strong("Target");
                        ui.strong("Bus");
                        ui.strong("Readiness");
                        ui.strong("Application");
                        ui.strong("Bootloader");
                        ui.strong("Update");
                        ui.end_row();

                        for name in target_names {
                            let capability = self.capability_state(name, now);
                            let available = capability == CapabilityState::Available;
                            let mut selected = self.selected_targets.contains(name);
                            if ui
                                .add_enabled(
                                    !self.running,
                                    eframe::egui::Checkbox::without_text(&mut selected),
                                )
                                .on_hover_text(if available {
                                    "Include this target in a normal update or arm it for recovery"
                                } else {
                                    "Can be selected for manual recovery; normal updates require recent bootloadable telemetry"
                                })
                                .changed()
                            {
                                if selected {
                                    self.selected_targets.insert(name.clone());
                                } else {
                                    self.selected_targets.remove(name);
                                }
                                self.confirming_update = false;
                            }

                            ui.strong(display_target_name(name));
                            let bus = self.target_bus(name).unwrap_or_default();
                            if self.bus_active(name) {
                                ui.label(bus);
                            } else {
                                ui.colored_label(ui.visuals().warn_fg_color, bus)
                                    .on_hover_text("This bus is not in the active CAN bus selection");
                            }
                            show_capability(ui, capability);
                            ui.label(
                                eframe::egui::RichText::new(self.hash_label(name, true, now))
                                    .monospace(),
                            );
                            ui.label(
                                eframe::egui::RichText::new(self.hash_label(name, false, now))
                                    .monospace(),
                            );
                            show_board_status(
                                ui,
                                self.board_statuses
                                    .get(name)
                                    .unwrap_or(&BoardUpdateStatus::Idle),
                            );
                            ui.end_row();
                        }
                    });
            });
        });
    }

    fn show_run_summary(&self, ui: &mut eframe::egui::Ui) {
        let mut completed = 0.0;
        for name in &self.run_board_names {
            completed += match self.board_statuses.get(name) {
                Some(BoardUpdateStatus::Completed) => 1.0,
                Some(BoardUpdateStatus::Uploading {
                    sent_bytes,
                    total_bytes,
                    ..
                }) if *total_bytes > 0 => *sent_bytes as f32 / *total_bytes as f32,
                _ => 0.0,
            };
        }

        let total = self.run_board_names.len();
        let fraction = if total == 0 {
            0.0
        } else {
            completed / total as f32
        };
        ui.strong(&self.status);
        ui.add(
            eframe::egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                .text(format!("{completed:.1} of {total} targets"))
                .animate(true),
        );
    }

    fn show_update_confirmation(
        &mut self,
        ui: &mut eframe::egui::Ui,
        ui_to_can_tx: &mpsc::Sender<daqcore::can_thread::CanThreadCommand>,
        package_names: &[String],
        selected_names: &[String],
        protocol_matches: &[ProtocolMatch],
        now: time::Instant,
    ) {
        eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong(format!(
                "Ready to update {} target{}",
                selected_names.len(),
                if selected_names.len() == 1 { "" } else { "s" }
            ));
            ui.label(
                selected_names
                    .iter()
                    .map(|name| display_target_name(name))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            ui.label(
                eframe::egui::RichText::new(
                    "Keep vehicle power and CAN connected until every target completes. An interrupted update must be retried.",
                )
                .small()
                .color(ui.visuals().warn_fg_color),
            );
            ui.label(
                eframe::egui::RichText::new(
                    "Arm sends no reset/start frame. After arming, manually reset or power-cycle the selected target; DaqApp starts the update when it reports READY.",
                )
                .small()
                .weak(),
            );
            if selected_names.len() > 1 {
                ui.label(
                    eframe::egui::RichText::new(
                        "Arm mode requires exactly one selected target; use Start update for multiple targets.",
                    )
                    .small()
                    .weak(),
                );
            }

            let selected_targets_available = selected_names.iter().all(|name| {
                self.capability_state(name, now) == CapabilityState::Available
            });
            if !selected_targets_available {
                ui.label(
                    eframe::egui::RichText::new(
                        "Start update requires recent bootloadable telemetry for every selected target. Arm one target for manual recovery.",
                    )
                    .small()
                    .weak(),
                );
            }

            let inactive_bus_targets: Vec<_> = selected_names
                .iter()
                .filter(|name| !self.bus_active(name))
                .collect();
            let selected_buses_active = inactive_bus_targets.is_empty();
            for name in &inactive_bus_targets {
                let bus = self.target_bus(name).unwrap_or("unknown bus");
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!(
                        "{} is on {bus}; select a CAN bus that includes {bus} to update it.",
                        display_target_name(name)
                    ),
                );
            }

            let has_protocol_warning = !protocol_matches.is_empty();
            if has_protocol_warning {
                ui.add_space(6.0);
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Warning: another bootloader/protocol sender was observed on this bus recently. This does not identify or stop the sender.",
                );
                for observation in protocol_matches {
                    ui.label(format!(
                        "{}: {} standard ID 0x{:03X}",
                        observation.boards.iter().map(|name| display_target_name(name)).collect::<Vec<_>>().join(", "),
                        observation.bus,
                        observation.id
                    ));
                }
                ui.label(
                    eframe::egui::RichText::new(
                        "Choosing either action acknowledges this warning for the current update.",
                    )
                    .small()
                    .weak(),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let start_label = if has_protocol_warning {
                    "Acknowledge warning & start update"
                } else {
                    "Start update"
                };

                let arm_label = if has_protocol_warning {
                    "Acknowledge warning & arm"
                } else {
                    "Arm and wait for READY"
                };

                let start_button = ui.add_enabled(
                    !selected_names.is_empty() && selected_targets_available && selected_buses_active,
                    eframe::egui::Button::new(start_label),
                );
                let arm_button = ui.add_enabled(
                    selected_names.len() == 1 && selected_buses_active,
                    eframe::egui::Button::new(arm_label),
                );
                let action = if start_button.clicked() {
                    Some(false)
                } else if arm_button.clicked() {
                    Some(true)
                } else {
                    None
                };

                if let Some(armed) = action {
                    if armed && selected_names.len() != 1 {
                        return;
                    }

                    let action_names = if armed {
                        vec![selected_names[0].clone()]
                    } else {
                        selected_names.to_vec()
                    };

                    let now = time::Instant::now();
                    if !armed
                        && !action_names.iter().all(|name| {
                            self.capability_state(name, now) == CapabilityState::Available
                        })
                    {
                        ui.ctx().request_repaint();
                        return;
                    }

                    let click_matches = self.refresh_protocol_state(now);
                    if !can_start_update(
                        !action_names.is_empty(),
                        &click_matches,
                        has_protocol_warning,
                    ) {
                        ui.ctx().request_repaint();
                        return;
                    }

                    let action_images = self.package.as_ref().into_iter()
                        .flat_map(|package| package.images.iter())
                        .filter(|image| action_names.contains(&image.name))
                        .cloned()
                        .collect();
                    let package = daqcore::firmware::protocol::FirmwarePackage { images: action_images };
                    let message = if armed {
                        daqcore::can_thread::CanThreadCommand::ArmFirmwareUpdate(package)
                    } else {
                        daqcore::can_thread::CanThreadCommand::StartFirmwareUpdate(package)
                    };

                    if ui_to_can_tx.send(message).is_ok() {
                        self.begin_run(package_names, &action_names);
                        self.running = true;
                        self.confirming_update = false;
                        self.status = if armed {
                            format!(
                                "Armed — waiting for READY from {}",
                                display_target_name(&action_names[0])
                            )
                        } else {
                            "Starting update…".to_string()
                        };
                        self.package_error = None;
                    } else {
                        self.package_error = Some(
                            "Could not start the update because the CAN worker is unavailable."
                                .to_string(),
                        );
                        self.confirming_update = false;
                    }
                }

                if ui.button("Back").clicked() {
                    self.confirming_update = false;
                }
            });
        });
    }

    fn begin_run(&mut self, package_names: &[String], selected_names: &[String]) {
        self.board_statuses = package_names
            .iter()
            .map(|name| (name.clone(), BoardUpdateStatus::Idle))
            .collect();
        self.run_board_names = selected_names.to_vec();
        for name in selected_names {
            self.board_statuses
                .insert(name.clone(), BoardUpdateStatus::Pending);
        }
    }

    fn observe_protocol_frame(&mut self, bus_id: u8, id: u32, decoded_name: Option<&str>) {
        if !is_protocol_frame_candidate(decoded_name) {
            return;
        }

        let Some(package) = &self.package else {
            return;
        };

        // Record every candidate; bus ownership is checked against the
        // current selection when matches are reported.
        if package
            .images
            .iter()
            .any(|image| image_protocol_ids(image).contains(&id))
        {
            self.protocol_observations
                .insert((bus_id, id), time::Instant::now());
        }
    }

    fn expire_protocol_observations(&mut self, now: time::Instant) {
        self.protocol_observations
            .retain(|_, seen| now.saturating_duration_since(*seen) <= PROTOCOL_OBSERVATION_TIMEOUT);
    }

    /// Report IDs seen on the same bus as the bootloader that owns them.
    /// The same ID on another bus is an unrelated message and is ignored.
    fn recent_protocol_matches(&self, now: time::Instant) -> Vec<ProtocolMatch> {
        let Some(package) = &self.package else {
            return Vec::new();
        };

        let mut matches: Vec<_> = self
            .protocol_observations
            .iter()
            .filter(|(_, seen)| {
                now.saturating_duration_since(**seen) <= PROTOCOL_OBSERVATION_TIMEOUT
            })
            .filter_map(|(&(bus_id, id), _)| {
                let boards: Vec<_> = package
                    .images
                    .iter()
                    .filter(|image| {
                        self.bus_ids.get(&image.can_bus) == Some(&bus_id)
                            && image_protocol_ids(image).contains(&id)
                    })
                    .map(|image| image.name.clone())
                    .collect();
                let bus = package
                    .images
                    .iter()
                    .find(|image| boards.contains(&image.name))?
                    .can_bus
                    .clone();
                Some(ProtocolMatch { bus, id, boards })
            })
            .collect();
        matches.sort_by(|a, b| (&a.bus, a.id).cmp(&(&b.bus, b.id)));
        matches
    }

    fn refresh_protocol_state(&mut self, now: time::Instant) -> Vec<ProtocolMatch> {
        self.expire_protocol_observations(now);
        self.recent_protocol_matches(now)
    }

    fn capability_state(&self, target: &str, now: time::Instant) -> CapabilityState {
        capability_state(self.observations.get(target), now, CAPABILITY_TIMEOUT)
    }

    fn target_bus(&self, target: &str) -> Option<&str> {
        self.package
            .as_ref()?
            .images
            .iter()
            .find(|image| image.name == target)
            .map(|image| image.can_bus.as_str())
    }

    /// Whether the target's bootloader bus is in the active bus selection.
    fn bus_active(&self, target: &str) -> bool {
        self.target_bus(target)
            .and_then(|bus| self.bus_ids.get(bus))
            .is_some_and(|bus_id| self.active_bus_ids.contains(bus_id))
    }

    fn hash_label(&self, target: &str, application: bool, now: time::Instant) -> String {
        let observation = self.observations.get(target).and_then(|observations| {
            if application {
                observations.application
            } else {
                observations.bootloader
            }
        });
        let Some(observation) = observation else {
            return "—".to_string();
        };

        let Some(git_hash) = observation.git_hash else {
            return "—".to_string();
        };

        let suffix = if now.duration_since(observation.last_seen) > CAPABILITY_TIMEOUT {
            " (stale)"
        } else {
            ""
        };
        format!("0x{git_hash:08X}{suffix}")
    }

    pub fn reset_database(&mut self) {
        self.observations.clear();
    }

    pub fn handle_can_message(&mut self, msg: &daqcore::can_thread::CanThreadEvent) {
        match msg {
            daqcore::can_thread::CanThreadEvent::Disconnection
            | daqcore::can_thread::CanThreadEvent::ConnectionSuccessful
            | daqcore::can_thread::CanThreadEvent::ConnectionFailed(_) => {
                self.protocol_observations.clear();
                return;
            }
            daqcore::can_thread::CanThreadEvent::Frame(frame) => {
                self.observe_protocol_frame(
                    frame.bus_id,
                    frame.identity,
                    frame.decoded.as_ref().map(|d| d.name()),
                );
            }
            _ => {}
        }

        if let daqcore::can_thread::CanThreadEvent::Frame(frame) = msg {
            let Some(parsed) = frame.decoded_view() else {
                return;
            };

            let (target, application) = match parsed.decoded.name() {
                "main_version" => ("main_module", true),
                "dash_version" => ("dashboard", true),
                "torque_vector_version" => ("torque_vector", true),
                "abox_version" => ("a_box", true),
                "front_driveline_version" => ("front_driveline", true),
                "rear_driveline_version" => ("rear_driveline", true),
                "pdu_version" => ("pdu", true),
                "bl_main_module_info" => ("main_module", false),
                "bl_dashboard_info" => ("dashboard", false),
                "bl_torque_vector_info" => ("torque_vector", false),
                "bl_a_box_info" => ("a_box", false),
                "bl_front_driveline_info" => ("front_driveline", false),
                "bl_rear_driveline_info" => ("rear_driveline", false),
                "bl_pdu_info" => ("pdu", false),
                _ => return,
            };

            let git_hash = parsed
                .decoded
                .signal("git_hash")
                .map(|signal| signal.int_rounded() as u32);
            let bootloadable = parsed
                .decoded
                .signal(if application { "bootloadable" } else { "flags" })
                .map(|signal| {
                    let raw_value = signal.int_rounded() as u32;
                    if application {
                        raw_value != 0
                    } else {
                        (raw_value & 1) != 0
                    }
                });
            let resident_git_hash = application
                .then(|| parsed.decoded.signal("bootloader_git_hash"))
                .flatten()
                .map(|signal| signal.int_rounded() as u32)
                .filter(|hash| *hash != 0);
            if git_hash.is_none() && resident_git_hash.is_none() && bootloadable.is_none() {
                return;
            }

            let observations = self.observations.entry(target.to_string()).or_default();
            let previous = if application {
                observations.application
            } else {
                observations.bootloader
            };

            let now = time::Instant::now();
            let observation = TelemetryObservation {
                git_hash: git_hash.or_else(|| previous.and_then(|previous| previous.git_hash)),
                bootloadable: bootloadable
                    .or_else(|| previous.and_then(|previous| previous.bootloadable)),
                last_seen: now,
            };

            if application {
                observations.application = Some(observation);
                if let Some(resident_git_hash) = resident_git_hash {
                    observations.bootloader = Some(TelemetryObservation {
                        git_hash: Some(resident_git_hash),
                        bootloadable,
                        last_seen: now,
                    });
                }
            } else {
                observations.bootloader = Some(observation);
            }

            return;
        }

        let daqcore::can_thread::CanThreadEvent::FirmwareProgress(progress) = msg else {
            return;
        };
        apply_progress(&mut self.board_statuses, &self.run_board_names, progress);
        self.running = progress.error.is_none() && progress.phase != "complete";
        self.confirming_update = false;
        self.status = if let Some(error) = &progress.error {
            if error.contains("cancelled") {
                "Update cancelled".to_string()
            } else {
                format!("Update failed: {error}")
            }
        } else if progress.phase == "complete" {
            "Update complete".to_string()
        } else {
            progress.phase.clone()
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProtocolMatch {
    bus: String,
    id: u32,
    boards: Vec<String>,
}

fn image_protocol_ids(image: &daqcore::firmware::protocol::FirmwareImage) -> [u32; 4] {
    [image.start_id, image.crc_id, image.jump_id, image.data_id]
}

fn is_protocol_frame_candidate(decoded_name: Option<&str>) -> bool {
    !decoded_name.is_some_and(|name| name.starts_with("bl_") && name.ends_with("_info"))
}

fn can_start_update(
    has_targets: bool,
    observations: &[ProtocolMatch],
    acknowledged_now: bool,
) -> bool {
    has_targets && (observations.is_empty() || acknowledged_now)
}

fn status_banner(ui: &mut eframe::egui::Ui, message: &str, color: eframe::egui::Color32) {
    eframe::egui::Frame::group(ui.style())
        .stroke(eframe::egui::Stroke::new(1.0_f32, color))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.colored_label(color, message);
        });
}

fn show_capability(ui: &mut eframe::egui::Ui, capability: CapabilityState) {
    match capability {
        CapabilityState::Available => {
            ui.label("Available");
        }
        CapabilityState::NotBootloadable => {
            ui.colored_label(ui.visuals().warn_fg_color, "Not bootloadable")
                .on_hover_text("The target is responding but does not advertise update support.");
        }
        CapabilityState::NoRecentTelemetry => {
            ui.label(eframe::egui::RichText::new("Waiting for telemetry").weak())
                .on_hover_text("No target telemetry has been received in the last 12 seconds.");
        }
    }
}

fn display_target_name(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn capability_state(
    observations: Option<&TargetObservations>,
    now: time::Instant,
    timeout: time::Duration,
) -> CapabilityState {
    let Some(observations) = observations else {
        return CapabilityState::NoRecentTelemetry;
    };

    let recent_application = observations
        .application
        .filter(|observation| now.duration_since(observation.last_seen) <= timeout);
    let recent_bootloader = observations
        .bootloader
        .filter(|observation| now.duration_since(observation.last_seen) <= timeout);
    let Some(observation) = recent_application.or(recent_bootloader) else {
        return CapabilityState::NoRecentTelemetry;
    };

    if observation.bootloadable == Some(true) {
        CapabilityState::Available
    } else {
        CapabilityState::NotBootloadable
    }
}

fn apply_progress(
    statuses: &mut HashMap<String, BoardUpdateStatus>,
    board_names: &[String],
    progress: &daqcore::firmware::FirmwareProgress,
) {
    if progress.phase == "complete" {
        for status in statuses.values_mut() {
            if !matches!(status, BoardUpdateStatus::Idle) {
                *status = BoardUpdateStatus::Completed;
            }
        }

        return;
    }

    if progress.board.is_empty() {
        if let Some(error) = &progress.error {
            for name in board_names {
                if matches!(statuses.get(name), Some(BoardUpdateStatus::Pending)) {
                    statuses.insert(name.clone(), BoardUpdateStatus::Failed(error.clone()));
                }
            }
        }

        return;
    }

    for name in board_names.iter().take(progress.board_index) {
        if matches!(
            statuses.get(name),
            Some(BoardUpdateStatus::Pending | BoardUpdateStatus::Uploading { .. })
        ) {
            statuses.insert(name.clone(), BoardUpdateStatus::Completed);
        }
    }

    let cancelled = progress
        .error
        .as_deref()
        .is_some_and(|error| error.contains("cancelled"));
    if let Some(status) = statuses.get_mut(&progress.board) {
        *status = if let Some(error) = &progress.error {
            if cancelled {
                BoardUpdateStatus::Cancelled
            } else {
                BoardUpdateStatus::Failed(error.clone())
            }
        } else {
            BoardUpdateStatus::Uploading {
                phase: progress.phase.clone(),
                sent_bytes: progress.sent_bytes,
                total_bytes: progress.total_bytes,
            }
        };
    }

    if progress.error.is_some() {
        let trailing_status = if cancelled {
            BoardUpdateStatus::Cancelled
        } else {
            BoardUpdateStatus::Skipped
        };

        for name in board_names.iter().skip(progress.board_index + 1) {
            if matches!(statuses.get(name), Some(BoardUpdateStatus::Pending)) {
                statuses.insert(name.clone(), trailing_status.clone());
            }
        }
    }
}

fn show_board_status(ui: &mut eframe::egui::Ui, status: &BoardUpdateStatus) {
    match status {
        BoardUpdateStatus::Idle => {
            ui.label(eframe::egui::RichText::new("Not selected").weak());
        }
        BoardUpdateStatus::Pending => {
            ui.label("Queued");
        }
        BoardUpdateStatus::Uploading {
            phase,
            sent_bytes,
            total_bytes,
        } => {
            ui.vertical(|ui| {
                ui.label(phase);
                let fraction = if *total_bytes == 0 {
                    0.0
                } else {
                    *sent_bytes as f32 / *total_bytes as f32
                };
                ui.add(
                    eframe::egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                        .desired_width(115.0)
                        .show_percentage(),
                );
            });
        }
        BoardUpdateStatus::Completed => {
            ui.strong("Complete");
        }
        BoardUpdateStatus::Failed(error) => {
            ui.colored_label(ui.visuals().error_fg_color, "Failed")
                .on_hover_text(error);
        }
        BoardUpdateStatus::Cancelled => {
            ui.colored_label(ui.visuals().warn_fg_color, "Cancelled");
        }
        BoardUpdateStatus::Skipped => {
            ui.label(eframe::egui::RichText::new("Skipped").weak());
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(
        name: &str,
        can_bus: &str,
        base_id: u32,
    ) -> daqcore::firmware::protocol::FirmwareImage {
        daqcore::firmware::protocol::FirmwareImage {
            name: name.into(),
            can_bus: can_bus.into(),
            bytes: vec![0; 4],
            crc32: 0,
            start_id: base_id,
            data_id: base_id + 1,
            response_id: base_id + 2,
            crc_id: base_id + 3,
            jump_id: base_id + 4,
        }
    }

    fn bootloader() -> Bootloader {
        let mut bootloader = Bootloader::new(1);
        bootloader.package = Some(daqcore::firmware::protocol::FirmwarePackage {
            images: vec![
                image("main_module", "VCAN", 0x20),
                image("front_driveline", "SCAN", 0x2C),
            ],
        });
        bootloader.bus_ids = [("VCAN", 0), ("MCAN", 1), ("SCAN", 3)]
            .into_iter()
            .map(|(name, id)| (name.to_owned(), id))
            .collect();
        bootloader
    }

    #[test]
    fn bootloader_id_on_owning_bus_warns() {
        let mut bootloader = bootloader();
        bootloader.observe_protocol_frame(0, 0x20, None);
        let matches = bootloader.recent_protocol_matches(time::Instant::now());
        assert_eq!(
            matches,
            vec![ProtocolMatch {
                bus: "VCAN".into(),
                id: 0x20,
                boards: vec!["main_module".into()],
            }]
        );
    }

    #[test]
    fn bootloader_id_on_other_bus_does_not_warn() {
        let mut bootloader = bootloader();
        // VCAN bootloader ID seen on MCAN and SCAN, SCAN bootloader ID on VCAN.
        bootloader.observe_protocol_frame(1, 0x20, None);
        bootloader.observe_protocol_frame(3, 0x20, None);
        bootloader.observe_protocol_frame(0, 0x2C, None);
        assert!(
            bootloader
                .recent_protocol_matches(time::Instant::now())
                .is_empty()
        );
    }
}
