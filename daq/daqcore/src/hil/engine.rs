use crate::{can_thread, frame, hil, superdbc};
use std::{collections::VecDeque, mem, path, time};

const UPDATE_INTERVAL: time::Duration = time::Duration::from_millis(50);

pub enum HilCommand {
    StartTest(hil::config::TestInfo),
    StartPreset(hil::config::PresetInfo),
    Stop,
}

pub struct HilQueuedTx {
    test_index: usize,
    message: hil::config::TxMessage,
    frame: frame::CanFrameTx,
}

impl HilQueuedTx {
    pub fn frame(&self) -> &frame::CanFrameTx {
        &self.frame
    }
}

pub struct HilPollResult {
    pub snapshot: Option<HilSnapshot>,
    pub diagnostics: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HilStatus {
    Idle,
    Running,
}

#[derive(Clone)]
pub struct HilSnapshot {
    pub status: HilStatus,
    pub elapsed_ms: u128,
    pub capture_complete: bool,
    pub preset: Option<hil::config::PresetInfo>,
    pub tests: Vec<hil::run::HilRunningTest>,
    pub start_error: Option<String>,
    pub finished: bool,
    pub skipped_from: Option<usize>,
}

impl HilSnapshot {
    pub fn idle() -> Self {
        Self {
            status: HilStatus::Idle,
            elapsed_ms: 0,
            capture_complete: true,
            preset: None,
            tests: Vec::new(),
            start_error: None,
            finished: false,
            skipped_from: None,
        }
    }
}

fn resolve_decoder<'a>(
    database: Option<&'a superdbc::database::Database>,
    selection: &can_thread::BusSelection,
) -> Result<
    (
        &'a superdbc::database::Database,
        Vec<&'a superdbc::database::Bus>,
    ),
    String,
> {
    database
        .and_then(|db| selection.resolve_buses(db).map(|buses| (db, buses)))
        .ok_or_else(|| "Decoder has not been loaded properly".to_owned())
}

fn encode_tx_frame(
    tx_message: &hil::config::TxMessage,
    database: &superdbc::database::Database,
    active_buses: &[&superdbc::database::Bus],
    selection: &can_thread::BusSelection,
) -> Result<frame::CanFrameTx, String> {
    let message = active_buses
        .iter()
        .flat_map(|bus| bus.messages())
        .find(|message| message.name() == tx_message.msg_name)
        .ok_or_else(|| {
            format!(
                "Message '{}' not found on CAN bus selection {:?}",
                tx_message.msg_name, selection
            )
        })?;

    let key = message.key();
    let values: Vec<(&str, f64)> = tx_message
        .signals
        .iter()
        .map(|(name, value)| (name.as_str(), *value))
        .collect();

    let encoded_message = database
        .encode(key.bus_id, key.identity, &values)
        .map_err(|error| error.to_string())?;

    frame::CanFrameTx::data(
        Some(key.bus_id),
        key.identity,
        message.is_extended_id(),
        encoded_message,
    )
}

struct HilRun {
    start_time: time::Instant,
    last_snapshot: time::Instant,
    capture_reported: bool,
    tx_queue: VecDeque<HilQueuedTx>,
    preset: Option<hil::config::PresetInfo>,
    tests: Vec<hil::run::HilRunningTest>,
    active_test: usize,
    active_start_time: time::Instant,
    stopped_early: bool,
}

impl HilRun {
    fn new(
        preset: Option<hil::config::PresetInfo>,
        tests: Vec<hil::run::HilRunningTest>,
        now: time::Instant,
    ) -> Self {
        Self {
            start_time: now,
            last_snapshot: now,
            capture_reported: false,
            tx_queue: VecDeque::new(),
            preset,
            tests,
            active_test: 0,
            active_start_time: now,
            stopped_early: false,
        }
    }

    fn mode(&self) -> hil::config::ExecutionMode {
        self.preset
            .as_ref()
            .map_or(hil::config::ExecutionMode::Parallel, |p| p.mode)
    }

    fn all_finished(&self) -> bool {
        self.stopped_early || self.tests.iter().all(|t| t.is_finished())
    }

    fn capture_complete(&self, now: time::Instant) -> bool {
        match self.mode() {
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                // Sequential tests advance as soon as their results are decided.
                self.stopped_early || self.active_test >= self.tests.len()
            }
            hil::config::ExecutionMode::Parallel => self
                .tests
                .iter()
                .all(|test| test.capture_complete(now.saturating_duration_since(self.start_time))),
        }
    }

    fn tick(&mut self, now: time::Instant) {
        if self.stopped_early {
            return;
        }

        let mode = self.mode();
        match mode {
            hil::config::ExecutionMode::Parallel => {
                let elapsed = now.saturating_duration_since(self.start_time);
                for test in &mut self.tests {
                    test.update_expect_statuses(elapsed);
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                let Some(test) = self.tests.get_mut(self.active_test) else {
                    return;
                };
                test.update_expect_statuses(now.saturating_duration_since(self.active_start_time));

                if test.is_finished() {
                    let stop_on_failure =
                        matches!(mode, hil::config::ExecutionMode::SequentialStopFail);
                    if stop_on_failure && test.has_failed() {
                        self.stopped_early = true;
                    } else {
                        self.active_test += 1;
                        self.active_start_time = now;
                    }
                }
            }
        }
    }

    fn process_parsed(&mut self, parsed: &frame::ParsedFrame, now: time::Instant) {
        if self.stopped_early {
            return;
        }

        let Some(decoded) = &parsed.decoded else {
            return;
        };

        match self.mode() {
            hil::config::ExecutionMode::Parallel => {
                let elapsed = now.saturating_duration_since(self.start_time);
                for test in &mut self.tests {
                    test.process_can(decoded, elapsed);
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                if let Some(test) = self.tests.get_mut(self.active_test) {
                    test.process_can(
                        decoded,
                        now.saturating_duration_since(self.active_start_time),
                    );
                }
            }
        }
    }

    fn queue_tx(
        &mut self,
        now: time::Instant,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
        errors: &mut Vec<String>,
    ) {
        if self.stopped_early {
            return;
        }

        let (database, active_buses) = match resolve_decoder(database, selection) {
            Ok(resolved) => resolved,
            Err(error) => {
                errors.push(error);
                return;
            }
        };

        match self.mode() {
            hil::config::ExecutionMode::Parallel => {
                let elapsed = now.saturating_duration_since(self.start_time);
                for test_index in 0..self.tests.len() {
                    self.queue_test_tx(
                        test_index,
                        elapsed,
                        database,
                        &active_buses,
                        selection,
                        errors,
                    );
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                let elapsed = now.saturating_duration_since(self.active_start_time);
                self.queue_test_tx(
                    self.active_test,
                    elapsed,
                    database,
                    &active_buses,
                    selection,
                    errors,
                );
            }
        }
    }

    fn queue_test_tx(
        &mut self,
        test_index: usize,
        elapsed: time::Duration,
        database: &superdbc::database::Database,
        active_buses: &[&superdbc::database::Bus],
        selection: &can_thread::BusSelection,
        errors: &mut Vec<String>,
    ) {
        let Some(test) = self.tests.get_mut(test_index) else {
            return;
        };
        if test.tx_remaining.is_empty() {
            return;
        }

        let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
        let pending = mem::take(&mut test.tx_remaining);
        let mut remaining = Vec::new();

        for tx_message in pending {
            if elapsed_ms < tx_message.timestamp {
                remaining.push(tx_message);
                continue;
            }

            match encode_tx_frame(&tx_message, database, active_buses, selection) {
                Ok(tx_frame) => {
                    self.tx_queue.push_back(HilQueuedTx {
                        test_index,
                        message: tx_message,
                        frame: tx_frame,
                    });
                }
                Err(error) => {
                    errors.push(format!(
                        "Error while encoding and converting TX message {}: {}",
                        tx_message.msg_name, error
                    ));
                    test.tx_completed
                        .push((tx_message, hil::run::TxResult::Failed));
                }
            }
        }

        test.tx_remaining = remaining;
    }

    fn fail_pending_tx(&mut self) {
        while let Some(entry) = self.tx_queue.pop_front() {
            self.record_tx(entry, hil::run::TxResult::Failed);
        }
    }

    fn record_tx(&mut self, entry: HilQueuedTx, result: hil::run::TxResult) {
        if let Some(test) = self.tests.get_mut(entry.test_index) {
            test.tx_completed.push((entry.message, result));
        }
    }

    fn snapshot(&self, now: time::Instant) -> HilSnapshot {
        HilSnapshot {
            status: HilStatus::Running,
            elapsed_ms: now.saturating_duration_since(self.start_time).as_millis(),
            capture_complete: self.capture_complete(now),
            preset: self.preset.clone(),
            tests: self.tests.clone(),
            start_error: None,
            finished: self.all_finished(),
            skipped_from: if self.stopped_early {
                Some(self.active_test + 1)
            } else {
                None
            },
        }
    }
}

enum HilState {
    Idle { start_error: Option<String> },
    Running(HilRun),
}

pub struct HilEngine {
    state: HilState,
    base: path::PathBuf,
}

impl HilEngine {
    pub fn new(base: path::PathBuf) -> Self {
        Self {
            state: HilState::Idle { start_error: None },
            base,
        }
    }

    pub fn stop(&mut self) -> HilSnapshot {
        self.state = HilState::Idle { start_error: None };
        HilSnapshot::idle()
    }

    pub fn handle_command(
        &mut self,
        command: HilCommand,
        now: time::Instant,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
    ) -> HilSnapshot {
        if !matches!(&command, HilCommand::Stop) && !self.allowed_start(database, selection) {
            return self.snapshot(now);
        }

        match command {
            HilCommand::StartTest(test_info) => {
                match hil::run::HilRunningTest::new(&self.base, &test_info) {
                    Ok(test) => self.state = HilState::Running(HilRun::new(None, vec![test], now)),
                    Err(err) => self.fail_start(format!("Failed to start test: {err}")),
                }
            }
            HilCommand::StartPreset(preset) => {
                let mut tests = Vec::with_capacity(preset.tests.len());
                for basename in &preset.tests {
                    match hil::run::HilRunningTest::from_basename(&self.base, basename) {
                        Ok(test) => tests.push(test),
                        Err(err) => {
                            self.fail_start(format!("Failed to start test: {err}"));
                            return self.snapshot(now);
                        }
                    }
                }
                self.state = HilState::Running(HilRun::new(Some(preset), tests, now));
            }
            HilCommand::Stop => {
                self.state = HilState::Idle { start_error: None };
            }
        }

        self.snapshot(now)
    }

    pub fn poll(
        &mut self,
        now: time::Instant,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
    ) -> HilPollResult {
        let HilState::Running(run) = &mut self.state else {
            return HilPollResult {
                snapshot: None,
                diagnostics: Vec::new(),
            };
        };

        run.tick(now);

        let mut diagnostics = Vec::new();
        if !run.all_finished() {
            run.queue_tx(now, database, selection, &mut diagnostics);
        }

        let complete = run.all_finished() && run.capture_complete(now);
        let interval_elapsed = now.saturating_duration_since(run.last_snapshot) >= UPDATE_INTERVAL;
        if run.capture_reported || (!complete && !interval_elapsed) {
            return HilPollResult {
                snapshot: None,
                diagnostics,
            };
        }

        if complete {
            run.fail_pending_tx();
        }
        run.last_snapshot = now;
        run.capture_reported = complete;

        HilPollResult {
            snapshot: Some(run.snapshot(now)),
            diagnostics,
        }
    }

    pub fn pop_tx(&mut self) -> Option<HilQueuedTx> {
        match &mut self.state {
            HilState::Running(run) => run.tx_queue.pop_front(),
            HilState::Idle { .. } => None,
        }
    }

    pub fn requeue_tx(&mut self, entry: HilQueuedTx) {
        if let HilState::Running(run) = &mut self.state {
            run.tx_queue.push_front(entry);
        }
    }

    pub fn record_tx(&mut self, entry: HilQueuedTx, result: hil::run::TxResult) {
        if let HilState::Running(run) = &mut self.state {
            run.record_tx(entry, result);
        }
    }

    pub fn process_parsed(&mut self, parsed: &frame::ParsedFrame, now: time::Instant) {
        if let HilState::Running(run) = &mut self.state {
            run.process_parsed(parsed, now);
        }
    }

    fn snapshot(&self, now: time::Instant) -> HilSnapshot {
        match &self.state {
            HilState::Idle { start_error } => HilSnapshot {
                start_error: start_error.clone(),
                ..HilSnapshot::idle()
            },
            HilState::Running(run) => run.snapshot(now),
        }
    }

    fn allowed_start(
        &mut self,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
    ) -> bool {
        if let Err(error) = resolve_decoder(database, selection) {
            self.fail_start(error);
            return false;
        }
        true
    }

    fn fail_start(&mut self, message: String) {
        self.state = HilState::Idle {
            start_error: Some(message),
        };
    }
}
