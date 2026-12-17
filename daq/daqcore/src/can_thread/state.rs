use crate::{can, can_thread, connection, driver, firmware, frame, hil};
use std::{ops, path, slice, sync::mpsc, time};

pub struct CanThreadState {
    out: mpsc::Sender<can_thread::CanThreadEvent>,
    connection: can_thread::connection::ConnectionManager,
    decoder: can_thread::decode::FrameDecoder,
    sends: can_thread::tx::SendTable,
    load: can::bus_load::BusLoadTracker,
    logger: Option<can::logger::DaqLogger>,
    firmware: can_thread::firmware_session::FirmwareSession,
    firmware_next_tx: time::Instant,
    hil: hil::engine::HilEngine,
}

impl CanThreadState {
    pub fn new(
        config: can_thread::CanThreadConfig,
        out: mpsc::Sender<can_thread::CanThreadEvent>,
    ) -> Self {
        let now = time::Instant::now();
        Self {
            out,
            connection: can_thread::connection::ConnectionManager::new(now),
            decoder: can_thread::decode::FrameDecoder::default(),
            sends: can_thread::tx::SendTable::default(),
            load: can::bus_load::BusLoadTracker::new(now),
            logger: config.log_folder.map(can::logger::DaqLogger::new),
            firmware: can_thread::firmware_session::FirmwareSession::default(),
            firmware_next_tx: now,
            hil: hil::engine::HilEngine::new(config.hil_dir),
        }
    }

    pub fn connected(&self) -> bool {
        self.connection.connected()
    }

    pub fn handle_command(
        &mut self,
        command: can_thread::CanThreadCommand,
    ) -> ops::ControlFlow<()> {
        match command {
            can_thread::CanThreadCommand::Stop => ops::ControlFlow::Break(()),
            can_thread::CanThreadCommand::Connect(source) => self.connect_source(source),
            can_thread::CanThreadCommand::SelectDatabase {
                request_id,
                selection,
            } => self.select_database(request_id, &selection),
            can_thread::CanThreadCommand::AddSendMessage(message) => self.add_send_message(message),
            can_thread::CanThreadCommand::DeleteSendMessage { key } => {
                self.sends.delete(key);
                ops::ControlFlow::Continue(())
            }
            can_thread::CanThreadCommand::UpdateLogFolder(path) => {
                self.update_log_folder(path);
                ops::ControlFlow::Continue(())
            }
            can_thread::CanThreadCommand::Hil(command) => {
                let snapshot = self.hil.handle_command(
                    command,
                    time::Instant::now(),
                    self.decoder.database(),
                    &self.decoder.selection(),
                );
                self.emit(can_thread::CanThreadEvent::Hil(snapshot))
            }
            can_thread::CanThreadCommand::StartFirmwareUpdate(package) => {
                self.start_firmware_update(package, false)
            }
            can_thread::CanThreadCommand::ArmFirmwareUpdate(package) => {
                self.start_firmware_update(package, true)
            }
            can_thread::CanThreadCommand::CancelFirmwareUpdate => self.cancel_firmware_update(),
        }
    }

    /// Advance one tick of scheduled work and CAN I/O.
    /// Returns `Continue(true)` if any CAN frames were read from the driver.
    pub fn step(&mut self) -> ops::ControlFlow<(), bool> {
        let now = time::Instant::now();
        self.step_connection(now)?;
        self.step_hil(now)?;
        self.step_sends(now)?;
        self.step_firmware()?;
        let got_frames = self.step_read()?;
        self.step_bus_load()?;
        ops::ControlFlow::Continue(got_frames)
    }

    /// Cancel active operations, flush logs, and close the driver on all shutdown paths.
    pub fn shutdown(&mut self) {
        if let Some(progress) = self.firmware.cancel() {
            // Best-effort during shutdown
            // Receiver may already be dropped
            let _ = self
                .out
                .send(can_thread::CanThreadEvent::FirmwareProgress(progress));
        }

        if let Some(logger) = &mut self.logger {
            logger.flush();
        }

        self.connection.close();
    }

    fn emit(&self, event: can_thread::CanThreadEvent) -> ops::ControlFlow<()> {
        match self.out.send(event) {
            Ok(()) => ops::ControlFlow::Continue(()),
            Err(_) => ops::ControlFlow::Break(()),
        }
    }

    fn fail_connection(&mut self, error: driver::DriverError) -> ops::ControlFlow<()> {
        self.connection.failed(time::Instant::now());
        self.emit(can_thread::CanThreadEvent::ConnectionFailed(
            error.to_string(),
        ))
    }

    fn connect_source(
        &mut self,
        source: Option<connection::ConnectionSource>,
    ) -> ops::ControlFlow<()> {
        self.cancel_firmware_update()?;
        let now = time::Instant::now();
        self.connection.select(source.clone(), now);
        self.load.reset(now);
        self.emit(can_thread::CanThreadEvent::SourceSelected(source))?;
        self.emit(can_thread::CanThreadEvent::Disconnection)
    }

    fn select_database(
        &mut self,
        request_id: u64,
        selection: &can_thread::DatabaseRequest,
    ) -> ops::ControlFlow<()> {
        let update = match self.decoder.select(selection) {
            Ok(update) => update,
            Err(error) => {
                return self.emit(can_thread::CanThreadEvent::DatabaseSelected {
                    request_id,
                    result: Err(error),
                });
            }
        };

        // Resolved firmware bus IDs belong to the previous selection
        self.cancel_firmware_update()?;
        self.sends.clear();
        let hil_snapshot = self.hil.stop();
        self.load.reset(time::Instant::now());
        if let Some(logger) = &mut self.logger {
            logger.flush();
        }

        self.emit(can_thread::CanThreadEvent::DatabaseSelected {
            request_id,
            result: Ok(update),
        })?;
        self.emit(can_thread::CanThreadEvent::Hil(hil_snapshot))
    }

    fn add_send_message(
        &mut self,
        message: can_thread::tx::AddSendMessage,
    ) -> ops::ControlFlow<()> {
        let key = message.key;
        if let Err(error) = self.sends.add(message) {
            self.emit(can_thread::CanThreadEvent::SendFailed {
                key,
                error,
                retrying: false,
            })?;
        }
        ops::ControlFlow::Continue(())
    }

    fn update_log_folder(&mut self, path: path::PathBuf) {
        match &mut self.logger {
            Some(logger) => logger.update_folder(path),
            None => self.logger = Some(can::logger::DaqLogger::new(path)),
        }
    }

    fn start_firmware_update(
        &mut self,
        package: firmware::protocol::FirmwarePackage,
        armed: bool,
    ) -> ops::ControlFlow<()> {
        let bus_ids = self.resolve_firmware_buses(&package);
        let progress = self.firmware.start(
            package,
            bus_ids,
            armed,
            self.connection.connected(),
            time::Instant::now(),
        );
        self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))
    }

    /// Map each image's bootloader bus name to an active SuperDBC bus ID.
    fn resolve_firmware_buses(
        &self,
        package: &firmware::protocol::FirmwarePackage,
    ) -> Result<Vec<u8>, String> {
        let database = self
            .decoder
            .database()
            .ok_or("load a SuperDBC before updating firmware")?;
        let active = self.decoder.active_buses();
        package
            .images
            .iter()
            .map(|image| {
                let bus = database
                    .bus(&image.can_bus)
                    .ok_or_else(|| format!("{} uses unknown bus {}", image.name, image.can_bus))?;
                if !active.iter().any(|active| active.bus_id() == bus.bus_id()) {
                    return Err(format!(
                        "{} is on {}; select a CAN bus that includes {}",
                        image.name, image.can_bus, image.can_bus
                    ));
                }
                Ok(bus.bus_id())
            })
            .collect()
    }

    fn cancel_firmware_update(&mut self) -> ops::ControlFlow<()> {
        if let Some(progress) = self.firmware.cancel() {
            self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
        }
        ops::ControlFlow::Continue(())
    }

    // Reconnect the selected source when its retry delay has elapsed.
    fn step_connection(&mut self, now: time::Instant) -> ops::ControlFlow<()> {
        let Some(result) = self.connection.connect(now, &self.decoder.active_buses()) else {
            return ops::ControlFlow::Continue(());
        };

        match result {
            Ok(()) => {
                if let Some(logger) = &mut self.logger {
                    logger.reset_start_time();
                }
                self.emit(can_thread::CanThreadEvent::ConnectionSuccessful)
            }
            Err(error) => self.emit(can_thread::CanThreadEvent::ConnectionFailed(error)),
        }
    }

    fn step_hil(&mut self, now: time::Instant) -> ops::ControlFlow<()> {
        let poll = self
            .hil
            .poll(now, self.decoder.database(), &self.decoder.selection());
        for error in poll.diagnostics {
            self.emit(can_thread::CanThreadEvent::Diagnostic(error))?;
        }
        if let Some(snapshot) = poll.snapshot {
            self.emit(can_thread::CanThreadEvent::Hil(snapshot))?;
        }
        ops::ControlFlow::Continue(())
    }

    // Ordinary and HIL sends are suspended while firmware owns transmission.
    fn step_sends(&mut self, now: time::Instant) -> ops::ControlFlow<()> {
        if !self.connection.connected() || self.firmware.active() {
            return ops::ControlFlow::Continue(());
        }

        self.send_scheduled_frames(now)?;
        if !self.connection.connected() {
            return ops::ControlFlow::Continue(());
        }

        self.send_hil_frames()
    }

    fn send_scheduled_frames(&mut self, now: time::Instant) -> ops::ControlFlow<()> {
        let (keys, frames): (Vec<_>, Vec<_>) = self.sends.due(now).into_iter().unzip();
        let mut offset = 0;

        while offset < frames.len() {
            let remaining = frames.len() - offset;
            match self.connection.write_frames(&frames[offset..]) {
                Ok(written) if written == 0 || written > remaining => {
                    return self.fail_connection(driver::DriverError::Write(
                        "driver returned invalid frame write count".into(),
                    ));
                }
                Ok(written) => {
                    let sent_at = time::Instant::now();
                    let timestamp = crate::time::Time::now();
                    for &key in &keys[offset..offset + written] {
                        let amount_left = self.sends.commit(key, sent_at);
                        self.emit(can_thread::CanThreadEvent::MessageSent {
                            key,
                            timestamp,
                            amount_left,
                        })?;
                    }
                    offset += written;
                }
                Err(error) => {
                    let key = keys[offset];
                    let unsupported = matches!(error, driver::DriverError::Unsupported(_));
                    self.emit(can_thread::CanThreadEvent::SendFailed {
                        key,
                        error: error.to_string(),
                        retrying: !unsupported,
                    })?;

                    if unsupported {
                        self.sends.delete(key);
                        offset += 1;
                        continue;
                    }

                    return self.fail_connection(error);
                }
            }
        }

        ops::ControlFlow::Continue(())
    }

    fn send_hil_frames(&mut self) -> ops::ControlFlow<()> {
        let mut pending = Vec::new();
        while let Some(entry) = self.hil.pop_tx() {
            pending.push(entry);
        }
        if pending.is_empty() {
            return ops::ControlFlow::Continue(());
        }

        let frames: Vec<_> = pending.iter().map(|entry| entry.frame().clone()).collect();
        let mut pending = pending.into_iter();
        let mut offset = 0;

        while offset < frames.len() {
            let remaining = frames.len() - offset;
            match self.connection.write_frames(&frames[offset..]) {
                Ok(written) if written == 0 || written > remaining => {
                    for entry in pending.rev() {
                        self.hil.requeue_tx(entry);
                    }
                    return self.fail_connection(driver::DriverError::Write(
                        "driver returned invalid frame write count".into(),
                    ));
                }
                Ok(written) => {
                    for entry in pending.by_ref().take(written) {
                        self.hil.record_tx(entry, hil::run::TxResult::Sent);
                    }
                    offset += written;
                }
                Err(error) => {
                    let unsupported = matches!(error, driver::DriverError::Unsupported(_));
                    self.emit(can_thread::CanThreadEvent::Diagnostic(format!(
                        "HIL TX send failed: {error}"
                    )))?;

                    if unsupported {
                        if let Some(entry) = pending.next() {
                            self.hil.record_tx(entry, hil::run::TxResult::Failed);
                        }
                        offset += 1;
                        continue;
                    }

                    for entry in pending.rev() {
                        self.hil.requeue_tx(entry);
                    }
                    return self.fail_connection(error);
                }
            }
        }

        ops::ControlFlow::Continue(())
    }

    // Pace firmware words
    // Note: don't block so RX traffic continues to drain
    fn step_firmware(&mut self) -> ops::ControlFlow<()> {
        let now = time::Instant::now();
        if !self.firmware.active() || !self.connection.connected() || now < self.firmware_next_tx {
            return ops::ControlFlow::Continue(());
        }

        let result = self.firmware.tick(now);
        if let Some(progress) = result.progress {
            self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
        }

        if let Some(frame) = result.frame {
            let write_result = frame
                .into_can_frame()
                .map_err(driver::DriverError::Write)
                .and_then(|tx_frame| self.connection.write_frames(slice::from_ref(&tx_frame)))
                .and_then(|written| {
                    if written == 1 {
                        Ok(())
                    } else {
                        Err(driver::DriverError::Write(
                            "driver returned invalid frame write count".into(),
                        ))
                    }
                });

            if let Err(error) = write_result {
                if let Some(progress) = self.firmware.fail(&error) {
                    self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
                }
                self.fail_connection(error)?;
            } else {
                self.firmware_next_tx =
                    time::Instant::now() + can_thread::firmware_session::FRAME_DELAY;
            }
        }

        ops::ControlFlow::Continue(())
    }

    // Each received frame is logged, decoded, then moved into an event.
    fn step_read(&mut self) -> ops::ControlFlow<(), bool> {
        if !self.connection.connected() {
            return ops::ControlFlow::Continue(false);
        }

        match self.connection.read() {
            Ok(frames) => {
                let got_frames = !frames.is_empty();
                for frame in frames {
                    self.process_frame(frame)?;
                }
                ops::ControlFlow::Continue(got_frames)
            }
            Err(driver::DriverError::Timeout) => ops::ControlFlow::Continue(false),
            Err(error) => {
                self.fail_connection(error)?;
                ops::ControlFlow::Continue(false)
            }
        }
    }

    fn process_frame(&mut self, frame: frame::CanFrame) -> ops::ControlFlow<()> {
        let raw_bus_id = self.decoder.raw_frame_bus(&frame);
        if let Some(logger) = &mut self.logger
            && let Err(error) = logger.log_frame(&frame, raw_bus_id)
        {
            self.emit(can_thread::CanThreadEvent::Diagnostic(error))?;
        }

        let now = time::Instant::now();
        let updating = self.firmware.active();
        if updating
            && let Some(progress) =
                self.firmware
                    .receive(frame.bus_id, frame.identity, &frame.data, now)
        {
            self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
        }

        let Some(bus_id) = self.decoder.resolve_frame_bus(&frame) else {
            return ops::ControlFlow::Continue(());
        };

        self.load
            .record_frame(bus_id, &frame, self.decoder.database(), now);

        let parsed = self.decoder.decode(frame, bus_id, crate::time::Time::now());
        if !updating {
            self.hil.process_parsed(&parsed, now);
        }

        self.emit(can_thread::CanThreadEvent::Frame(parsed))
    }

    fn step_bus_load(&mut self) -> ops::ControlFlow<()> {
        if let Some(buses) = self.load.poll(
            &self.decoder.active_buses(),
            self.connection.driver_speed(),
            time::Instant::now(),
        ) {
            self.emit(can_thread::CanThreadEvent::BusLoad {
                timestamp: crate::time::Time::now(),
                buses,
            })?;
        }
        ops::ControlFlow::Continue(())
    }
}
