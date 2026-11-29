use crate::{can_thread, frame, hil, superdbc};
use std::{collections::VecDeque, mem, path, time};

const UPDATE_INTERVAL: time::Duration = time::Duration::from_millis(50);

pub enum HilCommand {
    StartTest(hil::config::TestInfo),
    StartPreset(hil::config::PresetInfo),
    Stop,
}

pub struct HilQueuedTx {
    pub test_index: usize,
    pub message: hil::config::TxMessage,
    pub frame: frame::CanFrameTx,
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

enum HilState {
    Idle {
        start_error: Option<String>,
    },
    Running {
        start_time: time::Instant,
        last_snapshot: time::Instant,
        capture_reported: bool,
        tx_queue: VecDeque<HilQueuedTx>,
        preset: Option<hil::config::PresetInfo>,
        tests: Vec<hil::run::HilRunningTest>,
        active_test: usize,
        active_start_time: time::Instant,
        stopped_early: bool,
    },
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

    pub fn has_decoder(
        &self,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
    ) -> bool {
        database.is_some_and(|database| selection.resolve_buses(database).is_some())
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, HilState::Running { .. })
    }

    pub fn all_finished(&self) -> bool {
        match &self.state {
            HilState::Running {
                tests,
                stopped_early,
                ..
            } => *stopped_early || tests.iter().all(|t| t.is_finished()),
            HilState::Idle { .. } => false,
        }
    }

    pub fn capture_complete(&self, now: time::Instant) -> bool {
        match &self.state {
            HilState::Running {
                start_time,
                preset,
                tests,
                active_test,
                stopped_early,
                ..
            } => match preset
                .as_ref()
                .map_or(hil::config::ExecutionMode::Parallel, |p| p.mode)
            {
                hil::config::ExecutionMode::SequentialAlways
                | hil::config::ExecutionMode::SequentialStopFail => {
                    // Sequential tests advance as soon as their results are decided.
                    *stopped_early || *active_test >= tests.len()
                }
                hil::config::ExecutionMode::Parallel => tests
                    .iter()
                    .all(|test| test.capture_complete(now.saturating_duration_since(*start_time))),
            },
            HilState::Idle { .. } => true,
        }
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
                    Ok(test) => self.begin(None, vec![test], now),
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
                self.begin(Some(preset), tests, now);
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
        self.tick(now);
        if !self.is_running() {
            return HilPollResult {
                snapshot: None,
                diagnostics: Vec::new(),
            };
        }

        let mut diagnostics = Vec::new();
        if !self.all_finished()
            && let Err(error) = self.queue_tx(now, database, selection, &mut diagnostics)
        {
            diagnostics.push(error);
        }

        let complete = self.all_finished() && self.capture_complete(now);
        let should_emit = match &self.state {
            HilState::Running {
                last_snapshot,
                capture_reported,
                ..
            } => {
                !*capture_reported
                    && (complete
                        || now.saturating_duration_since(*last_snapshot) >= UPDATE_INTERVAL)
            }
            HilState::Idle { .. } => false,
        };

        if !should_emit {
            return HilPollResult {
                snapshot: None,
                diagnostics,
            };
        }

        if let HilState::Running {
            last_snapshot,
            capture_reported,
            tx_queue,
            tests,
            ..
        } = &mut self.state
        {
            if complete {
                for entry in tx_queue.drain(..) {
                    if let Some(test) = tests.get_mut(entry.test_index) {
                        test.tx_completed
                            .push((entry.message, hil::run::TxResult::Failed));
                    }
                }
            }
            *last_snapshot = now;
            *capture_reported = complete;
        }

        HilPollResult {
            snapshot: Some(self.snapshot(now)),
            diagnostics,
        }
    }

    pub fn pop_tx(&mut self) -> Option<HilQueuedTx> {
        match &mut self.state {
            HilState::Running { tx_queue, .. } => tx_queue.pop_front(),
            HilState::Idle { .. } => None,
        }
    }

    pub fn requeue_tx(&mut self, entry: HilQueuedTx) {
        if let HilState::Running { tx_queue, .. } = &mut self.state {
            tx_queue.push_front(entry);
        }
    }

    pub fn record_tx(
        &mut self,
        test_index: usize,
        message: hil::config::TxMessage,
        result: hil::run::TxResult,
    ) {
        if let HilState::Running { tests, .. } = &mut self.state
            && let Some(test) = tests.get_mut(test_index)
        {
            test.tx_completed.push((message, result));
        }
    }

    pub fn process_parsed(&mut self, parsed: &frame::ParsedFrame, now: time::Instant) {
        let HilState::Running {
            start_time,
            preset,
            tests,
            active_test,
            active_start_time,
            stopped_early,
            ..
        } = &mut self.state
        else {
            return;
        };

        if *stopped_early {
            return;
        }

        let Some(decoded) = &parsed.decoded else {
            return;
        };

        let mode = preset
            .as_ref()
            .map_or(hil::config::ExecutionMode::Parallel, |p| p.mode);

        match mode {
            hil::config::ExecutionMode::Parallel => {
                for test in tests.iter_mut() {
                    test.process_can(decoded, now.saturating_duration_since(*start_time));
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                if let Some(test) = tests.get_mut(*active_test) {
                    test.process_can(decoded, now.saturating_duration_since(*active_start_time));
                }
            }
        }
    }

    pub fn snapshot(&self, now: time::Instant) -> HilSnapshot {
        match &self.state {
            HilState::Idle { start_error } => HilSnapshot {
                status: HilStatus::Idle,
                elapsed_ms: 0,
                capture_complete: true,
                preset: None,
                tests: Vec::new(),
                start_error: start_error.clone(),
                finished: false,
                skipped_from: None,
            },
            HilState::Running {
                start_time,
                preset,
                tests,
                active_test,
                stopped_early,
                ..
            } => HilSnapshot {
                status: HilStatus::Running,
                elapsed_ms: now.saturating_duration_since(*start_time).as_millis(),
                capture_complete: self.capture_complete(now),
                preset: preset.clone(),
                tests: tests.clone(),
                start_error: None,
                finished: self.all_finished(),
                skipped_from: if *stopped_early {
                    Some(*active_test + 1)
                } else {
                    None
                },
            },
        }
    }

    fn tick(&mut self, now: time::Instant) {
        let HilState::Running {
            start_time,
            preset,
            tests,
            active_test,
            active_start_time,
            stopped_early,
            ..
        } = &mut self.state
        else {
            return;
        };

        if *stopped_early {
            return;
        }

        let mode = preset
            .as_ref()
            .map_or(hil::config::ExecutionMode::Parallel, |p| p.mode);

        match mode {
            hil::config::ExecutionMode::Parallel => {
                for test in tests.iter_mut() {
                    test.update_expect_statuses(now.saturating_duration_since(*start_time));
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                let Some(test) = tests.get_mut(*active_test) else {
                    return;
                };
                test.update_expect_statuses(now.saturating_duration_since(*active_start_time));

                if test.is_finished() {
                    let stop_on_failure =
                        matches!(mode, hil::config::ExecutionMode::SequentialStopFail);
                    if stop_on_failure && test.has_failed() {
                        *stopped_early = true;
                    } else {
                        *active_test += 1;
                        *active_start_time = now;
                    }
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
    ) -> Result<(), String> {
        let Some((database, active_buses)) = database.and_then(|database| {
            selection
                .resolve_buses(database)
                .map(|buses| (database, buses))
        }) else {
            return Err("Decoder has not been loaded properly".to_owned());
        };

        let HilState::Running {
            start_time,
            tx_queue,
            preset,
            tests,
            active_test,
            active_start_time,
            stopped_early,
            ..
        } = &mut self.state
        else {
            return Err("Hil is not running".to_owned());
        };

        if *stopped_early {
            return Ok(());
        }

        let mode = preset
            .as_ref()
            .map_or(hil::config::ExecutionMode::Parallel, |p| p.mode);
        match mode {
            hil::config::ExecutionMode::Parallel => {
                let elapsed = now.saturating_duration_since(*start_time);
                for (test_index, test) in tests.iter_mut().enumerate() {
                    Self::queue_test_tx(
                        test_index,
                        test,
                        elapsed,
                        database,
                        &active_buses,
                        selection,
                        tx_queue,
                        errors,
                    );
                }
            }
            hil::config::ExecutionMode::SequentialAlways
            | hil::config::ExecutionMode::SequentialStopFail => {
                if let Some(test) = tests.get_mut(*active_test) {
                    let elapsed = now.saturating_duration_since(*active_start_time);
                    Self::queue_test_tx(
                        *active_test,
                        test,
                        elapsed,
                        database,
                        &active_buses,
                        selection,
                        tx_queue,
                        errors,
                    );
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_test_tx(
        test_index: usize,
        test: &mut hil::run::HilRunningTest,
        elapsed: time::Duration,
        database: &superdbc::database::Database,
        active_buses: &[&superdbc::database::Bus],
        selection: &can_thread::BusSelection,
        tx_queue: &mut VecDeque<HilQueuedTx>,
        errors: &mut Vec<String>,
    ) {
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

            match Self::encode_tx_frame(&tx_message, database, active_buses, selection) {
                Ok(tx_frame) => {
                    tx_queue.push_back(HilQueuedTx {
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

    fn begin(
        &mut self,
        preset: Option<hil::config::PresetInfo>,
        tests: Vec<hil::run::HilRunningTest>,
        now: time::Instant,
    ) {
        self.state = HilState::Running {
            start_time: now,
            last_snapshot: now,
            capture_reported: false,
            tx_queue: VecDeque::new(),
            preset,
            tests,
            active_test: 0,
            active_start_time: now,
            stopped_early: false,
        };
    }

    fn allowed_start(
        &mut self,
        database: Option<&superdbc::database::Database>,
        selection: &can_thread::BusSelection,
    ) -> bool {
        if !self.has_decoder(database, selection) {
            self.fail_start("Decoder has not been loaded properly".to_owned());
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
