use crate::{can, can_thread, connection, driver, firmware, frame, hil, superdbc};
use std::{path, sync::mpsc, thread, time};

pub struct WorkerStop;
pub type WorkerResult<T = ()> = Result<T, WorkerStop>;

pub struct CanThreadState {
    out: mpsc::Sender<can_thread::CanThreadEvent>,
    connection: can_thread::connection::ConnectionManager,
    decoder: can_thread::decode::FrameDecoder,
    sends: can_thread::tx::SendTable,
    load: can::bus_load::BusLoadTracker,
    logger: Option<can::logger::DaqLogger>,
    firmware: can_thread::firmware_session::FirmwareSession,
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
            hil: hil::engine::HilEngine::new(config.hil_dir),
        }
    }

    pub fn connected(&self) -> bool {
        self.connection.connected()
    }

    pub fn handle_command(&mut self, command: can_thread::CanThreadCommand) -> WorkerResult {
        match command {
            can_thread::CanThreadCommand::Stop => Err(WorkerStop),
            can_thread::CanThreadCommand::Connect(source) => self.connect_source(source),
            can_thread::CanThreadCommand::SelectDatabase {
                request_id,
                selection,
            } => self.select_database(request_id, &selection),
            can_thread::CanThreadCommand::AddSendMessage(message) => self.add_send_message(message),
            can_thread::CanThreadCommand::DeleteSendMessage { key } => {
                self.sends.delete(key);
                Ok(())
            }
            can_thread::CanThreadCommand::UpdateLogFolder(path) => {
                self.update_log_folder(path);
                Ok(())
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
    /// Returns `Ok(true)` if any CAN frames were read from the driver.
    pub fn step(&mut self) -> WorkerResult<bool> {
        let now = time::Instant::now();
        self.step_connection(now)?;
        self.step_hil(now)?;
        self.step_sends(now)?;
        self.step_firmware()?;
        let got_frames = self.step_read()?;
        self.step_bus_load()?;
        Ok(got_frames)
    }

    /// Cancel active operations, flush logs, and close the driver on all shutdown paths.
    pub fn shutdown(&mut self) {
        if let Some(progress) = self.firmware.cancel() {
            // Best-effort during shutdown; the receiver may already be dropped.
            let _ = self
                .out
                .send(can_thread::CanThreadEvent::FirmwareProgress(progress));
        }

        if let Some(logger) = &mut self.logger {
            logger.flush();
        }

        self.connection.close();
    }

    fn emit(&self, event: can_thread::CanThreadEvent) -> WorkerResult {
        self.out.send(event).map_err(|_| WorkerStop)
    }

    fn fail_connection(&mut self, error: driver::DriverError) -> WorkerResult {
        self.connection.failed(time::Instant::now());
        self.emit(can_thread::CanThreadEvent::ConnectionFailed(
            error.to_string(),
        ))
    }

    fn connect_source(&mut self, source: Option<connection::ConnectionSource>) -> WorkerResult {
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
    ) -> WorkerResult {
        let update = match self.decoder.select(selection) {
            Ok(update) => update,
            Err(error) => {
                return self.emit(can_thread::CanThreadEvent::DatabaseSelected {
                    request_id,
                    result: Err(error),
                });
            }
        };

        self.sends.clear();
        let now = time::Instant::now();
        let hil_snapshot = self.hil.handle_command(
            hil::engine::HilCommand::Stop,
            now,
            self.decoder.database(),
            &self.decoder.selection(),
        );
        self.load.reset(now);
        if let Some(logger) = &mut self.logger {
            logger.flush();
        }

        self.emit(can_thread::CanThreadEvent::DatabaseSelected {
            request_id,
            result: Ok(update),
        })?;
        self.emit(can_thread::CanThreadEvent::Hil(hil_snapshot))
    }

    fn add_send_message(&mut self, message: can_thread::tx::AddSendMessage) -> WorkerResult {
        let key = message.key;
        if let Err(error) = self.sends.add(message) {
            self.emit(can_thread::CanThreadEvent::SendFailed {
                key,
                error,
                retrying: false,
            })?;
        }
        Ok(())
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
    ) -> WorkerResult {
        let progress = self.firmware.start(
            package,
            armed,
            self.connection.connected(),
            time::Instant::now(),
        );
        self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))
    }

    fn cancel_firmware_update(&mut self) -> WorkerResult {
        if let Some(progress) = self.firmware.cancel() {
            self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
        }
        Ok(())
    }

    // Reconnect the selected source when its retry delay has elapsed.
    fn step_connection(&mut self, now: time::Instant) -> WorkerResult {
        let Some(result) = self.connection.connect(now, &self.decoder.active_buses()) else {
            return Ok(());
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

    fn step_hil(&mut self, now: time::Instant) -> WorkerResult {
        let poll = self
            .hil
            .poll(now, self.decoder.database(), &self.decoder.selection());
        for error in poll.diagnostics {
            self.emit(can_thread::CanThreadEvent::Diagnostic(error))?;
        }
        if let Some(snapshot) = poll.snapshot {
            self.emit(can_thread::CanThreadEvent::Hil(snapshot))?;
        }
        Ok(())
    }

    // Ordinary and HIL sends are suspended while firmware owns transmission.
    fn step_sends(&mut self, now: time::Instant) -> WorkerResult {
        if !self.connection.connected() || self.firmware.active() {
            return Ok(());
        }

        for (key, tx_frame) in self.sends.due(now) {
            if !self.send_scheduled_frame(key, tx_frame)? {
                return Ok(());
            }
        }

        self.step_hil_sends()
    }

    fn send_scheduled_frame(
        &mut self,
        key: superdbc::message::MessageKey,
        tx_frame: frame::CanFrameTx,
    ) -> WorkerResult<bool> {
        match self.connection.write(tx_frame) {
            Ok(()) => {
                let amount_left = self.sends.commit(key, time::Instant::now());
                self.emit(can_thread::CanThreadEvent::MessageSent {
                    key,
                    timestamp: crate::time::Time::now(),
                    amount_left,
                })?;
                Ok(true)
            }
            Err(error) => {
                let unsupported = matches!(error, driver::DriverError::Unsupported(_));
                self.emit(can_thread::CanThreadEvent::SendFailed {
                    key,
                    error: error.to_string(),
                    retrying: !unsupported,
                })?;

                if unsupported {
                    self.sends.delete(key);
                    return Ok(true);
                }

                self.fail_connection(error)?;
                Ok(false)
            }
        }
    }

    fn step_hil_sends(&mut self) -> WorkerResult {
        while self.connection.connected()
            && let Some(entry) = self.hil.pop_tx()
        {
            if !self.send_hil_frame(entry)? {
                break;
            }
        }
        Ok(())
    }

    fn send_hil_frame(&mut self, entry: hil::engine::HilQueuedTx) -> WorkerResult<bool> {
        match self.connection.write(entry.frame.clone()) {
            Ok(()) => {
                self.hil
                    .record_tx(entry.test_index, entry.message, hil::run::TxResult::Sent);
                Ok(true)
            }
            Err(error) => {
                let unsupported = matches!(error, driver::DriverError::Unsupported(_));
                self.emit(can_thread::CanThreadEvent::Diagnostic(format!(
                    "HIL TX send failed: {error}"
                )))?;

                if unsupported {
                    self.hil
                        .record_tx(entry.test_index, entry.message, hil::run::TxResult::Failed);
                    return Ok(true);
                }

                self.hil.requeue_tx(entry);
                self.fail_connection(error)?;
                Ok(false)
            }
        }
    }

    // Pace firmware words in bounded bursts to protect the target RX queue.
    fn step_firmware(&mut self) -> WorkerResult {
        if !self.firmware.active() || !self.connection.connected() {
            return Ok(());
        }

        for _ in 0..can_thread::firmware_session::FRAMES_PER_BURST {
            let result = self.firmware.tick(time::Instant::now());
            if let Some(progress) = result.progress {
                self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
            }

            let Some(frame) = result.frame else {
                break;
            };

            let write_result = frame
                .into_can_frame()
                .map_err(driver::DriverError::Write)
                .and_then(|tx_frame| self.connection.write(tx_frame));

            if let Err(error) = write_result {
                if let Some(progress) = self.firmware.fail(&error) {
                    self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
                }
                self.fail_connection(error)?;
                break;
            }

            thread::sleep(can_thread::firmware_session::FRAME_DELAY);
        }

        Ok(())
    }

    // Each received frame is logged, decoded, then moved into an event.
    fn step_read(&mut self) -> WorkerResult<bool> {
        if !self.connection.connected() {
            return Ok(false);
        }

        match self.connection.read() {
            Ok(frames) => {
                let got_frames = !frames.is_empty();
                for frame in frames {
                    self.process_frame(frame)?;
                }
                Ok(got_frames)
            }
            Err(driver::DriverError::Timeout) => Ok(false),
            Err(error) => {
                self.fail_connection(error)?;
                Ok(false)
            }
        }
    }

    fn process_frame(&mut self, frame: frame::CanFrame) -> WorkerResult {
        let raw_bus_id = self.decoder.raw_frame_bus(&frame);
        if let Some(logger) = &mut self.logger
            && let Err(error) = logger.log_frame(&frame, raw_bus_id)
        {
            self.emit(can_thread::CanThreadEvent::Diagnostic(error))?;
        }

        let now = time::Instant::now();
        let updating = self.firmware.active();
        if updating && let Some(progress) = self.firmware.receive(frame.identity, &frame.data, now)
        {
            self.emit(can_thread::CanThreadEvent::FirmwareProgress(progress))?;
        }

        let Some(bus_id) = self.decoder.resolve_frame_bus(&frame) else {
            return Ok(());
        };
        self.load.record_frame(bus_id, frame.data.len(), now);

        let parsed = self.decoder.decode(frame, bus_id, crate::time::Time::now());
        if !updating {
            self.hil.process_parsed(&parsed, now);
        }

        self.emit(can_thread::CanThreadEvent::Frame(parsed))
    }

    fn step_bus_load(&mut self) -> WorkerResult {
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
        Ok(())
    }
}
