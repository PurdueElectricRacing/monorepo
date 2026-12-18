use crate::driver;
use std::mem;

#[derive(Default)]
pub struct LoopbackDriver {
    queued: Vec<daqcore::frame::CanFrame>,
}

impl driver::Driver for LoopbackDriver {
    fn read_frames(&mut self) -> driver::DriverResult<Vec<daqcore::frame::CanFrame>> {
        if self.queued.is_empty() {
            return Err(driver::DriverError::Timeout);
        }
        Ok(mem::take(&mut self.queued))
    }

    fn write_frames(
        &mut self,
        tx_frames: &[daqcore::frame::CanFrameTx],
    ) -> driver::DriverResult<usize> {
        self.queued
            .extend(tx_frames.iter().map(|tx_frame| tx_frame.frame.clone()));
        Ok(tx_frames.len())
    }
}
