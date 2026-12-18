use crate::{driver, firmware};
use std::time;

pub const FRAME_DELAY: time::Duration = time::Duration::from_millis(4);

#[derive(Default)]
pub struct FirmwareSession(Option<firmware::updater::FirmwareUpdater>);

impl FirmwareSession {
    pub fn active(&self) -> bool {
        self.0.is_some()
    }

    pub fn start(
        &mut self,
        package: firmware::protocol::FirmwarePackage,
        bus_ids: Result<Vec<u8>, String>,
        armed: bool,
        connected: bool,
        now: time::Instant,
    ) -> firmware::FirmwareProgress {
        let invalid_image = package.images.iter().any(|image| {
            image.bytes.is_empty() || image.bytes.len() > firmware::protocol::APPLICATION_SLOT_SIZE
        });

        let error = if self.active() {
            Some("another firmware update is running".to_owned())
        } else if !connected {
            Some("CAN source is disconnected".to_owned())
        } else if package.images.is_empty() {
            Some("firmware package is empty".to_owned())
        } else if invalid_image {
            Some("firmware image must fit the 480 KiB application slot".to_owned())
        } else if armed && package.images.len() != 1 {
            Some("armed updates require exactly one target".to_owned())
        } else {
            bus_ids.as_ref().err().cloned()
        };

        let (Ok(bus_ids), None) = (bus_ids, &error) else {
            return firmware::FirmwareProgress {
                board: String::new(),
                board_index: 0,
                board_count: package.images.len(),
                phase: "failed".into(),
                sent_bytes: 0,
                total_bytes: 0,
                error,
            };
        };

        let (updater, progress) = if armed {
            firmware::updater::FirmwareUpdater::new_armed(package, bus_ids, now)
        } else {
            firmware::updater::FirmwareUpdater::new(package, bus_ids, now)
        };
        self.0 = Some(updater);
        progress
    }

    pub fn cancel(&mut self) -> Option<firmware::FirmwareProgress> {
        self.0.take().map(|mut u| u.cancel())
    }

    pub fn fail(&mut self, error: &driver::DriverError) -> Option<firmware::FirmwareProgress> {
        let mut progress = self.cancel()?;
        progress.error = Some(format!("firmware write failed: {error}"));
        Some(progress)
    }

    pub fn tick(&mut self, now: time::Instant) -> firmware::updater::TickResult {
        let result = match &mut self.0 {
            Some(updater) => updater.tick(now),
            None => firmware::updater::TickResult {
                frame: None,
                progress: None,
            },
        };

        self.finish();
        result
    }

    pub fn receive(
        &mut self,
        bus_id: Option<u8>,
        id: u32,
        data: &[u8],
        now: time::Instant,
    ) -> Option<firmware::FirmwareProgress> {
        let progress = self
            .0
            .as_mut()
            .and_then(|updater| updater.on_response(bus_id, id, data, now));

        self.finish();
        progress
    }

    fn finish(&mut self) {
        if self.0.as_ref().is_some_and(|u| u.is_finished()) {
            self.0 = None;
        }
    }
}
