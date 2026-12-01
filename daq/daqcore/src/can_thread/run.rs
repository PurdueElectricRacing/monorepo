use crate::can_thread;
use std::{ops, sync::mpsc, time};

const DISCONNECTED_WAIT: time::Duration = time::Duration::from_millis(50);
const CONNECTED_IDLE_WAIT: time::Duration = time::Duration::from_millis(2);

pub fn run(
    config: can_thread::CanThreadConfig,
    out: mpsc::Sender<can_thread::CanThreadEvent>,
    commands: mpsc::Receiver<can_thread::CanThreadCommand>,
) {
    let mut state = can_thread::state::CanThreadState::new(config, out);

    loop {
        if drain_commands(&mut state, &commands).is_break() {
            break;
        }

        let ops::ControlFlow::Continue(got_frames) = state.step() else {
            break;
        };

        let wait = poll_wait(state.connected(), got_frames);
        match commands.recv_timeout(wait) {
            Ok(command) => {
                if state.handle_command(command).is_break() {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    state.shutdown();
}

// Apply pending commands before advancing scheduled work or reading CAN.
fn drain_commands(
    state: &mut can_thread::state::CanThreadState,
    commands: &mpsc::Receiver<can_thread::CanThreadCommand>,
) -> ops::ControlFlow<()> {
    loop {
        match commands.try_recv() {
            Ok(command) => state.handle_command(command)?,
            Err(mpsc::TryRecvError::Empty) => return ops::ControlFlow::Continue(()),
            Err(mpsc::TryRecvError::Disconnected) => return ops::ControlFlow::Break(()),
        }
    }
}

fn poll_wait(connected: bool, got_frames: bool) -> time::Duration {
    if !connected {
        DISCONNECTED_WAIT
    } else if got_frames {
        // Drain queued traffic without delaying the next read; commands and
        // scheduled work still run between driver batches.
        time::Duration::ZERO
    } else {
        CONNECTED_IDLE_WAIT
    }
}
