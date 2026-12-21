pub mod clock;
pub mod decode;
pub mod lod;
pub mod states;
pub mod stitcher;

use crate::frame;
use std::mem;

/// 3-bit bus ID occupying the top bits of `RawFrame::raw_can_id`.
pub const BUS_ID_MASK: u32 = 0xE000_0000;
pub const BUS_ID_OFFSET: u8 = 29;
pub const MAX_BUS_ID: u8 = (BUS_ID_MASK >> BUS_ID_OFFSET) as u8;

pub const MIN_VALID_LOG_YEAR: i32 = 2026;
pub const MAX_VALID_LOG_YEAR: i32 = 2027;

/// Upper bound on plausible MCU uptime ticks used to discard corrupted flash words.
pub const MAX_PLAUSIBLE_MCU_TICKS_MS: u32 = 3 * 86_400_000;
/// Maximum forward tick gap before starting a new boot epoch.
pub const MAX_JUMP_MS: u32 = 300_000;
/// Maximum tick delta when chaining rotated `.log` files into the same boot epoch.
pub const CONTINUATION_MAX_GAP_MS: u32 = 5_000;
/// Bounds partition size so each Parquet slice stays fast to decode, prune, and upload.
pub const MAX_PARTITION_SPAN_MS: i64 = 15 * 60 * 1_000;
/// Medium-zoom overview resolution, keeping a full partition under ~9,000 points per signal.
pub const BUCKET_10HZ_MS: i64 = 100;
/// Day-wide scrubbing overview resolution, keeping an 8-hour track day under ~28,800 points per signal.
pub const BUCKET_1HZ_MS: i64 = 1_000;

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

#[derive(Debug, Clone, Copy)]
pub struct LogFileInput<'a> {
    pub file_name: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceFileMeta {
    pub file_name: String,
    pub byte_size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StitchedFrame {
    pub frame: RawFrame,
    pub source_file_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootEpoch {
    pub boot_epoch: u32,
    pub frames: Vec<StitchedFrame>,
    pub source_file_indices: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StitchedLogs {
    pub files: Vec<SourceFileMeta>,
    pub epochs: Vec<BootEpoch>,
}
