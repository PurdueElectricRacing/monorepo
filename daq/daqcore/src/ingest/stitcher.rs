//! Pure in-RAM `.log` frame parsing and filename-agnostic boot-epoch stitching.

use crate::ingest;
use std::{cmp, mem};

/// Decode 16-byte raw frames from an in-RAM `.log` byte slice.
///
/// Trailing partial bytes are ignored with a warning and implausible tick values are skipped.
pub fn parse_raw_frames(bytes: &[u8], source_label: &str) -> Vec<ingest::RawFrame> {
    let frame_size = mem::size_of::<ingest::RawFrame>();

    if !bytes.len().is_multiple_of(frame_size) {
        log::warn!(
            "Log {} has length {} which is not a multiple of frame size {}. Skipping trailing partial frame.",
            source_label,
            bytes.len(),
            frame_size
        );
    }

    let chunks = bytes.chunks_exact(frame_size);
    let mut frames = Vec::with_capacity(chunks.len());

    for raw_chunk in chunks {
        let frame: ingest::RawFrame = bytemuck::pod_read_unaligned(raw_chunk);
        if frame.ticks_ms > ingest::MAX_PLAUSIBLE_MCU_TICKS_MS {
            log::warn!(
                "Log {source_label}: skipping frame with implausible ticks_ms {}",
                frame.ticks_ms
            );
            continue;
        }
        frames.push(frame);
    }

    frames
}

/// Split a stream of frames whenever MCU ticks reset, roll over, or jump beyond `MAX_JUMP_MS`.
pub fn split_monotonic_segments(
    frames: Vec<ingest::StitchedFrame>,
) -> Vec<Vec<ingest::StitchedFrame>> {
    let mut segments = Vec::new();
    let mut current = Vec::new();
    let mut last_ticks = None;

    for item in frames {
        let ticks = item.frame.ticks_ms;
        if let Some(prev) = last_ticks
            && (ticks < prev || ticks - prev > ingest::MAX_JUMP_MS)
            && !current.is_empty()
        {
            segments.push(current);
            current = Vec::new();
        }
        last_ticks = Some(ticks);
        current.push(item);
    }

    if !current.is_empty() {
        segments.push(current);
    }

    segments
}

/// Stitch a set of in-RAM `.log` files into contiguous MCU boot epochs.
///
/// Each file is split internally on tick discontinuities (handling `FA_OPEN_APPEND` across
/// reboots), then chained across files by `ticks_ms` continuity. Because chaining depends only
/// on MCU ticks and natural filename order, it handles numbered files (`log-0.log`, `log-1.log`,
/// ...) and legacy timestamped files (`log-20YY-MM-DD--HH-MM-SS.log`) uniformly.
pub fn stitch_logs(inputs: &[ingest::LogFileInput<'_>]) -> ingest::StitchedLogs {
    let mut ordered: Vec<&ingest::LogFileInput<'_>> = inputs.iter().collect();
    ordered.sort_by(|a, b| natural_cmp(a.file_name, b.file_name));

    let mut files = Vec::with_capacity(ordered.len());
    let mut active_epochs: Vec<Vec<ingest::StitchedFrame>> = Vec::new();

    for (file_idx, input) in ordered.into_iter().enumerate() {
        files.push(ingest::SourceFileMeta {
            file_name: input.file_name.to_owned(),
            byte_size: input.bytes.len(),
        });

        let file_frames: Vec<ingest::StitchedFrame> =
            parse_raw_frames(input.bytes, input.file_name)
                .into_iter()
                .map(|frame| ingest::StitchedFrame {
                    frame,
                    source_file_idx: file_idx,
                })
                .collect();

        for seg in split_monotonic_segments(file_frames) {
            let Some(seg_first_ticks) = seg.first().map(|f| f.frame.ticks_ms) else {
                continue;
            };

            // Only chain onto an epoch whose tail came from an earlier file so distinct boots
            // appended within the same file never re-merge.
            let matched = active_epochs.iter_mut().find(|epoch| {
                epoch.last().is_some_and(|last| {
                    last.source_file_idx != file_idx
                        && seg_first_ticks >= last.frame.ticks_ms
                        && seg_first_ticks - last.frame.ticks_ms <= ingest::CONTINUATION_MAX_GAP_MS
                })
            });

            if let Some(epoch) = matched {
                epoch.extend(seg);
            } else {
                active_epochs.push(seg);
            }
        }
    }

    let epochs = active_epochs
        .into_iter()
        .enumerate()
        .map(|(idx, mut frames)| {
            frames.sort_by_key(|f| f.frame.ticks_ms);

            let mut source_file_indices: Vec<usize> =
                frames.iter().map(|f| f.source_file_idx).collect();
            source_file_indices.sort_unstable();
            source_file_indices.dedup();

            ingest::BootEpoch {
                boot_epoch: idx as u32,
                frames,
                source_file_indices,
            }
        })
        .collect();

    ingest::StitchedLogs { files, epochs }
}

/// Natural filename order so `log-0.log < log-2.log < log-10.log < log-2026-...`.
fn natural_cmp(a: &str, b: &str) -> cmp::Ordering {
    let (mut ai, mut bi) = (a.as_bytes(), b.as_bytes());

    while !ai.is_empty() && !bi.is_empty() {
        if ai[0].is_ascii_digit() && bi[0].is_ascii_digit() {
            let a_end = ai
                .iter()
                .position(|c| !c.is_ascii_digit())
                .unwrap_or(ai.len());
            let b_end = bi
                .iter()
                .position(|c| !c.is_ascii_digit())
                .unwrap_or(bi.len());

            let a_num = trim_leading_zeros(&ai[..a_end]);
            let b_num = trim_leading_zeros(&bi[..b_end]);

            let ord = a_num.len().cmp(&b_num.len()).then_with(|| a_num.cmp(b_num));
            if ord != cmp::Ordering::Equal {
                return ord;
            }
            ai = &ai[a_end..];
            bi = &bi[b_end..];
        } else {
            let ord = ai[0].cmp(&bi[0]);
            if ord != cmp::Ordering::Equal {
                return ord;
            }
            ai = &ai[1..];
            bi = &bi[1..];
        }
    }

    ai.len().cmp(&bi.len()).then_with(|| a.cmp(b))
}

fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_nonzero = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    &digits[first_nonzero..]
}
