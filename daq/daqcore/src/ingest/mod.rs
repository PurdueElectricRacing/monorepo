//! Pure in-RAM `.log` capture stitching and 3-tier clock correlation.

pub mod clock;
pub mod stitcher;

use crate::frame;
use std::mem;

/// 3-bit bus ID mask occupying the top bits of `RawFrame::raw_can_id`.
pub const BUS_ID_MASK: u32 = 0xE000_0000;
/// Bit shift of the 3-bit bus ID inside `RawFrame::raw_can_id`.
pub const BUS_ID_OFFSET: u8 = 29;
/// Highest valid bus ID encodable in the 3-bit bus tag.
pub const MAX_BUS_ID: u8 = (BUS_ID_MASK >> BUS_ID_OFFSET) as u8;

/// Minimum calendar year accepted for RTC filenames and GPS timestamps.
pub const MIN_VALID_LOG_YEAR: i32 = 2020;
/// Maximum calendar year accepted for RTC filenames and GPS timestamps.
pub const MAX_VALID_LOG_YEAR: i32 = 2100;

/// Upper bound on plausible MCU uptime ticks (7 days) used to discard erased flash words.
pub const MAX_PLAUSIBLE_MCU_TICKS_MS: u32 = 7 * 86_400_000;
/// Maximum forward tick gap within a single contiguous boot epoch (5 minutes).
pub const MAX_JUMP_MS: u32 = 300_000;
/// Maximum RTC filename gap between rotated 1-minute files in the same boot (1.5x 60s rotation).
pub const RTC_FILE_ROTATION_MAX_GAP_MS: i64 = 90_000;
/// Maximum tick delta when pairing a pre-RTC `log-0.log` segment to an RTC continuation file.
pub const CONTINUATION_MAX_GAP_MS: u32 = 5_000;

/// Exact 16-byte binary record written to SD card and desktop `.log` files.
///
/// Layout matches `timestamped_frame_t` in firmware.
#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Copy, Clone, Debug, PartialEq, Eq)]
pub struct RawFrame {
    pub ticks_ms: u32,
    pub raw_can_id: u32,
    pub payload: [u8; frame::CLASSIC_CAN_MAX_BYTES],
}

const _: () = assert!(mem::size_of::<RawFrame>() == 16);

impl RawFrame {
    /// Pack a classic CAN frame with its 3-bit bus tag into the 16-byte `.log` record format.
    pub fn new(
        ticks_ms: u32,
        identity: frame::CanIdentity,
        bus_id: u8,
        payload: [u8; frame::CLASSIC_CAN_MAX_BYTES],
    ) -> Result<Self, String> {
        if bus_id > MAX_BUS_ID {
            return Err(format!(
                "bus_id {bus_id} exceeds maximum loggable bus {MAX_BUS_ID}"
            ));
        }
        if identity > frame::EXTENDED_ID_MASK {
            return Err(format!(
                "CAN identity 0x{identity:X} exceeds 29-bit extended ID range"
            ));
        }
        Ok(Self {
            ticks_ms,
            raw_can_id: identity | (u32::from(bus_id) << BUS_ID_OFFSET),
            payload,
        })
    }

    pub fn bus_id(&self) -> u8 {
        ((self.raw_can_id & BUS_ID_MASK) >> BUS_ID_OFFSET) as u8
    }

    pub fn can_identity(&self) -> frame::CanIdentity {
        self.raw_can_id & !BUS_ID_MASK
    }
}

/// Caller-supplied in-RAM `.log` file payload and optional filesystem mtime.
#[derive(Debug, Clone, Copy)]
pub struct LogFileInput<'a> {
    pub file_name: &'a str,
    pub bytes: &'a [u8],
    pub mtime_unix_ms: Option<i64>,
}

/// Provenance metadata captured for each input `.log` file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceFileMeta {
    pub file_name: String,
    pub rtc_timestamp_ms: Option<i64>,
    pub mtime_unix_ms: Option<i64>,
    pub byte_size: usize,
}

/// A raw 16-byte CAN frame tagged with its originating file index in `StitchedLogs::files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StitchedFrame {
    pub frame: RawFrame,
    pub source_file_idx: usize,
}

/// Contiguous MCU boot session reconstructed from one or more 1-minute `.log` files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootEpoch {
    pub boot_epoch: u32,
    pub frames: Vec<StitchedFrame>,
    /// Indices into `StitchedLogs::files` that contributed frames or RTC anchors to this boot.
    pub source_file_indices: Vec<usize>,
}

/// Complete output of stitching a batch of in-RAM `.log` files into boot epochs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StitchedLogs {
    pub files: Vec<SourceFileMeta>,
    pub epochs: Vec<BootEpoch>,
}
