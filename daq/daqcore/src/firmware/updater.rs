use crate::{firmware, frame};
use std::time;

// Values mirror bootloader_status_t in firmware/common/can_library/generated/can_types.h.
// Keeping the wire constants here avoids coupling the host updater to generated
// C headers.
const PROTOCOL_VERSION: u32 = 1;
const READY: u8 = 0x00;
const ACK: u8 = 0x01;
const CRC_ERROR: u8 = 0x03;

// Flash erase/verification operations get a longer timeout; all retries remain bounded.
const BOOT_TIMEOUT: time::Duration = time::Duration::from_secs(5);
const JUMP_DELAY: time::Duration = time::Duration::from_millis(700);
const MAX_RETRIES: u8 = 3;

#[derive(Clone, Debug)]
pub struct OutboundFrame {
    pub bus_id: u8,
    pub id: u32,
    pub data: Vec<u8>,
}

impl OutboundFrame {
    /// Convert a bootloader frame to a standard CAN transmit frame.
    pub fn into_can_frame(self) -> Result<frame::CanFrameTx, String> {
        frame::CanFrameTx::data(Some(self.bus_id), self.id, false, self.data)
    }
}

#[derive(Debug)]
enum Stage {
    Armed,
    WaitReady,
    WaitStartAck,
    SendingData,
    WaitCrcAck,
    WaitJump,
    Finished,
}

pub struct FirmwareUpdater {
    package: firmware::protocol::FirmwarePackage,
    /// Resolved SuperDBC bus ID for each image, in package order.
    bus_ids: Vec<u8>,
    board_index: usize,
    byte_offset: usize,
    stage: Stage,
    pending_frame: Option<OutboundFrame>,
    deadline: time::Instant,
    retries: u8,
}

pub struct TickResult {
    pub frame: Option<OutboundFrame>,
    pub progress: Option<firmware::FirmwareProgress>,
}

impl FirmwareUpdater {
    /// Start with a request that either resets the application or begins an
    /// update directly when the board is already in its bootloader.
    pub fn new(
        package: firmware::protocol::FirmwarePackage,
        bus_ids: Vec<u8>,
        now: time::Instant,
    ) -> (Self, firmware::FirmwareProgress) {
        Self::new_with_arm(package, bus_ids, false, now)
    }

    /// Wait for one target's READY frame without sending a reset request.
    pub fn new_armed(
        package: firmware::protocol::FirmwarePackage,
        bus_ids: Vec<u8>,
        now: time::Instant,
    ) -> (Self, firmware::FirmwareProgress) {
        Self::new_with_arm(package, bus_ids, true, now)
    }

    fn new_with_arm(
        package: firmware::protocol::FirmwarePackage,
        bus_ids: Vec<u8>,
        armed: bool,
        now: time::Instant,
    ) -> (Self, firmware::FirmwareProgress) {
        debug_assert_eq!(package.images.len(), bus_ids.len());
        let stage = if armed {
            Stage::Armed
        } else {
            Stage::WaitReady
        };

        let mut updater = Self {
            package,
            bus_ids,
            board_index: 0,
            byte_offset: 0,
            stage,
            pending_frame: None,
            deadline: now + BOOT_TIMEOUT,
            retries: 0,
        };

        if !armed {
            updater.pending_frame = Some(updater.start_frame());
        }

        let phase = if armed {
            "armed; waiting for READY"
        } else {
            "requesting bootloader"
        };

        let progress = updater.progress(phase, None);
        (updater, progress)
    }

    fn current_image(&self) -> &firmware::protocol::FirmwareImage {
        &self.package.images[self.board_index]
    }

    fn current_bus_id(&self) -> u8 {
        self.bus_ids[self.board_index]
    }

    fn frame(&self, id: u32, data: Vec<u8>) -> OutboundFrame {
        OutboundFrame {
            bus_id: self.current_bus_id(),
            id,
            data,
        }
    }

    fn start_frame(&self) -> OutboundFrame {
        let image = self.current_image();
        self.frame(image.start_id, argument(image.bytes.len() as u32))
    }

    fn crc_frame(&self) -> OutboundFrame {
        let image = self.current_image();
        self.frame(image.crc_id, argument(image.crc32))
    }

    fn jump_frame(&self) -> OutboundFrame {
        self.frame(self.current_image().jump_id, argument(0))
    }

    fn progress(
        &self,
        phase: impl Into<String>,
        error: Option<String>,
    ) -> firmware::FirmwareProgress {
        let image = self.current_image();
        firmware::FirmwareProgress {
            board: image.name.clone(),
            board_index: self.board_index,
            board_count: self.package.images.len(),
            phase: phase.into(),
            sent_bytes: self.byte_offset,
            total_bytes: image.bytes.len(),
            error,
        }
    }

    fn fail(&mut self, error: String) -> firmware::FirmwareProgress {
        self.stage = Stage::Finished;
        self.progress("failed", Some(error))
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.stage, Stage::Finished)
    }

    /// Stop locally. The target is intentionally not reset here; the UI should
    /// treat a mid-transfer cancellation as a node that may still be in the
    /// bootloader and should be updated again before vehicle use.
    pub fn cancel(&mut self) -> firmware::FirmwareProgress {
        self.fail("cancelled by user".to_string())
    }

    pub fn tick(&mut self, now: time::Instant) -> TickResult {
        if self.is_finished() {
            return TickResult {
                frame: None,
                progress: None,
            };
        }

        if let Some(frame) = self.pending_frame.take() {
            return TickResult {
                frame: Some(frame),
                progress: None,
            };
        }

        if matches!(self.stage, Stage::Armed) {
            return TickResult {
                frame: None,
                progress: None,
            };
        }

        if now >= self.deadline {
            let (frame, phase) = match self.stage {
                Stage::WaitReady => (Some(self.start_frame()), "retrying bootloader request"),
                Stage::WaitStartAck => (Some(self.start_frame()), "retrying erase"),
                Stage::WaitCrcAck => (Some(self.crc_frame()), "retrying CRC"),
                Stage::WaitJump => {
                    // JUMP transfers control to the application and has no response.
                    if self.board_index + 1 < self.package.images.len() {
                        self.board_index += 1;
                        self.byte_offset = 0;
                        self.stage = Stage::WaitReady;
                        self.retries = 0;
                        self.deadline = now + BOOT_TIMEOUT;
                        let frame = self.start_frame();
                        return TickResult {
                            frame: Some(frame),
                            progress: Some(self.progress("requesting bootloader", None)),
                        };
                    }
                    self.stage = Stage::Finished;
                    return TickResult {
                        frame: None,
                        progress: Some(self.progress("complete", None)),
                    };
                }
                Stage::Armed => {
                    return TickResult {
                        frame: None,
                        progress: None,
                    };
                }
                Stage::SendingData | Stage::Finished => (None, ""),
            };

            if let Some(frame) = frame {
                if self.retries >= MAX_RETRIES {
                    let progress =
                        self.fail(format!("no response from {}", self.current_image().name));
                    return TickResult {
                        frame: None,
                        progress: Some(progress),
                    };
                }
                self.retries += 1;
                self.deadline = now + BOOT_TIMEOUT;
                return TickResult {
                    frame: Some(frame),
                    progress: Some(self.progress(phase, None)),
                };
            }
        }

        if matches!(self.stage, Stage::SendingData) {
            if self.byte_offset >= self.current_image().bytes.len() {
                let crc_frame = self.crc_frame();
                self.stage = Stage::WaitCrcAck;
                self.deadline = now + BOOT_TIMEOUT;
                self.retries = 0;
                return TickResult {
                    frame: Some(crc_frame),
                    progress: Some(self.progress("verifying CRC", None)),
                };
            }

            // FirmwarePackage::load guarantees a four-byte boundary, so each
            // slice below is exactly one target data word. The three-byte
            // little-endian index covers every word in the 480 KiB slot.
            let index = (self.byte_offset / 4) as u32;
            let frame = {
                let image = self.current_image();
                let word = &image.bytes[self.byte_offset..self.byte_offset + 4];
                OutboundFrame {
                    bus_id: self.current_bus_id(),
                    id: image.data_id,
                    data: vec![
                        (index & 0xFF) as u8,
                        (index >> 8) as u8,
                        (index >> 16) as u8,
                        word[0],
                        word[1],
                        word[2],
                        word[3],
                    ],
                }
            };
            self.byte_offset += 4;
            let image_len = self.current_image().bytes.len();
            let progress =
                if self.byte_offset.is_multiple_of(4 * 32) || self.byte_offset == image_len {
                    Some(self.progress("uploading", None))
                } else {
                    None
                };
            return TickResult {
                frame: Some(frame),
                progress,
            };
        }

        TickResult {
            frame: None,
            progress: None,
        }
    }

    /// Consume a response from the active board; unrelated traffic is ignored.
    /// `bus_id` is `None` for single-bus drivers that do not report a bus.
    pub fn on_response(
        &mut self,
        bus_id: Option<u8>,
        id: u32,
        data: &[u8],
        now: time::Instant,
    ) -> Option<firmware::FirmwareProgress> {
        let other_bus = bus_id.is_some_and(|bus_id| bus_id != self.current_bus_id());
        if self.is_finished()
            || other_bus
            || id != self.current_image().response_id
            || data.len() < 5
        {
            return None;
        }

        let status = data[0];
        if matches!(self.stage, Stage::Armed)
            && (data.len() != 5
                || status != READY
                || u32::from_le_bytes([data[1], data[2], data[3], data[4]]) != PROTOCOL_VERSION)
        {
            return None;
        }
        // Response detail uses the same little-endian uint32 representation as
        // command arguments and the firmware metadata CRC.
        let detail = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
        let image_name = self.current_image().name.clone();
        let image_size = self.current_image().bytes.len() as u32;
        let image_crc = self.current_image().crc32;

        if status == CRC_ERROR {
            return Some(self.fail(format!("CRC rejected by {image_name}")));
        }

        if status != READY && status != ACK {
            return Some(self.fail(format!("bootloader error 0x{status:02X} from {image_name}")));
        }

        let invalid_detail = match self.stage {
            Stage::Armed if status == READY => detail != PROTOCOL_VERSION,
            Stage::Armed => true,
            Stage::WaitReady if status == READY => detail != PROTOCOL_VERSION,
            Stage::WaitReady | Stage::WaitStartAck if status == ACK => detail != image_size,
            Stage::WaitCrcAck if status == ACK => detail != image_crc,
            _ => false,
        };

        if invalid_detail {
            return Some(self.fail(format!("invalid response from {image_name}")));
        }

        match self.stage {
            Stage::Armed if status == READY => {
                let start_frame = self.start_frame();
                self.stage = Stage::WaitStartAck;
                self.deadline = now + BOOT_TIMEOUT;
                self.retries = 0;
                self.pending_frame = Some(start_frame);
                Some(self.progress("erasing application pages", None))
            }
            Stage::WaitReady if status == READY => {
                // READY confirms the bootloader is listening; START now erases
                // the pages covering the requested application image.
                let start_frame = self.start_frame();
                self.stage = Stage::WaitStartAck;
                self.deadline = now + BOOT_TIMEOUT;
                self.retries = 0;
                self.pending_frame = Some(start_frame);
                Some(self.progress("erasing application pages", None))
            }
            Stage::WaitReady if status == ACK => {
                self.stage = Stage::SendingData;
                self.retries = 0;
                Some(self.progress("uploading", None))
            }
            Stage::WaitStartAck if status == ACK => {
                self.stage = Stage::SendingData;
                self.retries = 0;
                Some(self.progress("uploading", None))
            }
            Stage::WaitCrcAck if status == ACK => {
                let jump_frame = self.jump_frame();
                self.stage = Stage::WaitJump;
                self.deadline = now + JUMP_DELAY;
                self.pending_frame = Some(jump_frame);
                Some(self.progress("launching application", None))
            }
            _ => None,
        }
    }
}

fn argument(argument: u32) -> Vec<u8> {
    argument.to_le_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VCAN: u8 = 0;
    const SCAN: u8 = 3;

    fn image(name: &str, can_bus: &str, base_id: u32) -> firmware::protocol::FirmwareImage {
        let bytes = vec![0xAA; 4];
        firmware::protocol::FirmwareImage {
            name: name.into(),
            can_bus: can_bus.into(),
            crc32: firmware::protocol::crc32_words(&bytes),
            bytes,
            start_id: base_id,
            data_id: base_id + 1,
            response_id: base_id + 2,
            crc_id: base_id + 3,
            jump_id: base_id + 4,
        }
    }

    fn response(status: u8, detail: u32) -> Vec<u8> {
        let mut data = vec![status];
        data.extend(detail.to_le_bytes());
        data
    }

    fn two_bus_updater(now: time::Instant) -> FirmwareUpdater {
        let package = firmware::protocol::FirmwarePackage {
            images: vec![
                image("dashboard", "VCAN", 0x20),
                image("front_driveline", "SCAN", 0x2C),
            ],
        };
        FirmwareUpdater::new(package, vec![VCAN, SCAN], now).0
    }

    #[test]
    fn frames_carry_target_bus() {
        let now = time::Instant::now();
        let mut updater = two_bus_updater(now);
        let frame = updater.tick(now).frame.unwrap();
        assert_eq!((frame.bus_id, frame.id), (VCAN, 0x20));
        let tx = frame.into_can_frame().unwrap();
        assert_eq!(tx.frame.bus_id, Some(VCAN));
    }

    #[test]
    fn response_on_other_bus_is_ignored() {
        let now = time::Instant::now();
        let mut updater = two_bus_updater(now);
        updater.tick(now);
        let ready = response(READY, PROTOCOL_VERSION);
        assert!(updater.on_response(Some(SCAN), 0x22, &ready, now).is_none());
        assert!(updater.on_response(Some(VCAN), 0x22, &ready, now).is_some());
    }

    #[test]
    fn response_without_bus_is_accepted() {
        let now = time::Instant::now();
        let mut updater = two_bus_updater(now);
        updater.tick(now);
        let ready = response(READY, PROTOCOL_VERSION);
        assert!(updater.on_response(None, 0x22, &ready, now).is_some());
    }

    #[test]
    fn sequential_update_switches_bus() {
        let mut now = time::Instant::now();
        let mut updater = two_bus_updater(now);
        let mut sent = Vec::new();

        for (bus, response_id) in [(VCAN, 0x22), (SCAN, 0x2E)] {
            let crc = updater.current_image().crc32;
            let replies = [
                response(READY, PROTOCOL_VERSION),
                response(ACK, 4),
                response(ACK, crc),
            ];
            for reply in replies {
                while let Some(frame) = updater.tick(now).frame {
                    sent.push(frame);
                }
                assert!(
                    updater
                        .on_response(Some(bus), response_id, &reply, now)
                        .is_some()
                );
            }
            // Drain JUMP, then let the jump delay elapse to advance.
            while let Some(frame) = updater.tick(now).frame {
                sent.push(frame);
            }
            now += JUMP_DELAY;
            if let Some(frame) = updater.tick(now).frame {
                sent.push(frame);
            }
        }

        assert!(updater.is_finished());
        assert!(sent.iter().all(|frame| match frame.id {
            0x20..=0x24 => frame.bus_id == VCAN,
            0x2C..=0x30 => frame.bus_id == SCAN,
            _ => false,
        }));
        assert!(sent.iter().any(|frame| frame.bus_id == SCAN));
    }
}
