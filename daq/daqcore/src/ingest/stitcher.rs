//! Pure in-RAM `.log` frame parsing and boot-epoch stitching.

use crate::ingest;
use std::{cmp, mem};

/// Parse a firmware BCD RTC filename (`log-20YY-MM-DD--HH-MM-SS.log`) into Unix UTC milliseconds.
///
/// Returns `None` for pre-RTC filenames such as `log-0.log`, invalid calendar dates,
/// or timestamps outside `MIN_VALID_LOG_YEAR..=MAX_VALID_LOG_YEAR`.
pub fn parse_rtc_filename_ms(file_name: &str) -> Option<i64> {
    let body = file_name.strip_prefix("log-20")?.strip_suffix(".log")?;
    let (date_part, time_part) = body.split_once("--")?;

    let mut date_iter = date_part.splitn(3, '-');
    let yy_str = date_iter.next()?;
    let mm_str = date_iter.next()?;
    let dd_str = date_iter.next()?;

    let mut time_iter = time_part.splitn(3, '-');
    let hh_str = time_iter.next()?;
    let min_str = time_iter.next()?;
    let ss_str = time_iter.next()?;

    if [yy_str, mm_str, dd_str, hh_str, min_str, ss_str]
        .iter()
        .any(|part| part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }

    let yy: i32 = yy_str.parse().ok()?;
    let month: u32 = mm_str.parse().ok()?;
    let day: u32 = dd_str.parse().ok()?;
    let hour: u32 = hh_str.parse().ok()?;
    let minute: u32 = min_str.parse().ok()?;
    let second: u32 = ss_str.parse().ok()?;

    let full_year = 2000 + yy;
    if !(ingest::MIN_VALID_LOG_YEAR..=ingest::MAX_VALID_LOG_YEAR).contains(&full_year) {
        return None;
    }

    let naive_dt = chrono::NaiveDate::from_ymd_opt(full_year, month, day)?
        .and_hms_opt(hour, minute, second)?;
    Some(naive_dt.and_utc().timestamp_millis())
}

/// Decode 16-byte raw frames from an in-RAM `.log` byte slice.
///
/// Power loss on the SD card can leave a trailing partial record or erased `0xFF` words;
/// partial trailing bytes are ignored with a warning and implausible tick values are skipped.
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
/// Firmware appends pre-RTC first-minute frames to `log-0.log` (`FA_OPEN_APPEND`) before
/// rotating to BCD-named `log-20YY-MM-DD--HH-MM-SS.log` files once the RTC is valid.
/// Input file order does not affect the result: files are ordered deterministically before
/// grouping and pairing.
pub fn stitch_logs(inputs: &[ingest::LogFileInput<'_>]) -> ingest::StitchedLogs {
    let mut ordered: Vec<(Option<i64>, &ingest::LogFileInput<'_>)> = inputs
        .iter()
        .map(|input| (parse_rtc_filename_ms(input.file_name), input))
        .collect();

    // Place pre-RTC files before RTC files and sort RTC files chronologically so stitching
    // is deterministic regardless of host filesystem directory iteration order.
    ordered.sort_by(|(rtc_a, in_a), (rtc_b, in_b)| match (rtc_a, rtc_b) {
        (None, None) => in_a.file_name.cmp(in_b.file_name),
        (None, Some(_)) => cmp::Ordering::Less,
        (Some(_), None) => cmp::Ordering::Greater,
        (Some(ta), Some(tb)) => ta.cmp(tb).then_with(|| in_a.file_name.cmp(in_b.file_name)),
    });

    let mut files = Vec::with_capacity(ordered.len());
    let mut frames_by_file: Vec<Vec<ingest::StitchedFrame>> = Vec::with_capacity(ordered.len());

    for (file_idx, (rtc_timestamp_ms, input)) in ordered.into_iter().enumerate() {
        files.push(ingest::SourceFileMeta {
            file_name: input.file_name.to_owned(),
            rtc_timestamp_ms,
            mtime_unix_ms: input.mtime_unix_ms,
            byte_size: input.bytes.len(),
        });

        let parsed = parse_raw_frames(input.bytes, input.file_name)
            .into_iter()
            .map(|frame| ingest::StitchedFrame {
                frame,
                source_file_idx: file_idx,
            })
            .collect();
        frames_by_file.push(parsed);
    }

    let has_non_rtc = files.iter().any(|f| f.rtc_timestamp_ms.is_none());
    let has_rtc = files.iter().any(|f| f.rtc_timestamp_ms.is_some());

    if !has_non_rtc || !has_rtc {
        let all_frames: Vec<ingest::StitchedFrame> = frames_by_file.into_iter().flatten().collect();
        let epochs = finalize_epochs(
            split_monotonic_segments(all_frames)
                .into_iter()
                .map(|frames| (frames, Vec::new()))
                .collect(),
        );
        return ingest::StitchedLogs { files, epochs };
    }

    let mut non_rtc_frames = Vec::new();
    for (file_idx, file_meta) in files.iter().enumerate() {
        if file_meta.rtc_timestamp_ms.is_none() {
            non_rtc_frames.extend(mem::take(&mut frames_by_file[file_idx]));
        }
    }
    let non_rtc_segments = split_monotonic_segments(non_rtc_frames);

    struct RtcBootGroup {
        file_indices: Vec<usize>,
        frames: Vec<ingest::StitchedFrame>,
    }

    let mut rtc_boots: Vec<RtcBootGroup> = Vec::new();
    let mut prev_rtc_ms: Option<i64> = None;

    for (file_idx, file_meta) in files.iter().enumerate() {
        let Some(rtc_ms) = file_meta.rtc_timestamp_ms else {
            continue;
        };
        let file_frames = mem::take(&mut frames_by_file[file_idx]);
        let file_first_ticks = file_frames.first().map(|f| f.frame.ticks_ms);

        let starts_new_boot = match rtc_boots.last() {
            None => true,
            Some(cur_boot) => {
                let rtc_gap_exceeded = prev_rtc_ms
                    .is_some_and(|prev| rtc_ms - prev > ingest::RTC_FILE_ROTATION_MAX_GAP_MS);
                let tick_jump_exceeded = match (cur_boot.frames.last(), file_first_ticks) {
                    (Some(last_f), Some(first_t)) => {
                        first_t < last_f.frame.ticks_ms
                            || first_t - last_f.frame.ticks_ms > ingest::MAX_JUMP_MS
                    }
                    _ => false,
                };
                rtc_gap_exceeded || tick_jump_exceeded
            }
        };

        if starts_new_boot {
            rtc_boots.push(RtcBootGroup {
                file_indices: vec![file_idx],
                frames: file_frames,
            });
        } else if let Some(cur_boot) = rtc_boots.last_mut() {
            cur_boot.file_indices.push(file_idx);
            cur_boot.frames.extend(file_frames);
        }

        prev_rtc_ms = Some(rtc_ms);
    }

    let mut raw_epochs: Vec<(Vec<ingest::StitchedFrame>, Vec<usize>)> = Vec::new();

    if non_rtc_segments.len() == rtc_boots.len() {
        for (mut seg, boot) in non_rtc_segments.into_iter().zip(rtc_boots) {
            if boot.frames.is_empty() {
                raw_epochs.push((seg, boot.file_indices));
            } else {
                seg.extend(boot.frames);
                for split in split_monotonic_segments(seg) {
                    raw_epochs.push((split, Vec::new()));
                }
            }
        }
    } else {
        let mut used_boots = vec![false; rtc_boots.len()];

        for mut seg in non_rtc_segments {
            let seg_last_ticks = seg.last().map(|f| f.frame.ticks_ms).unwrap_or(0);
            let matched_idx = rtc_boots.iter().enumerate().position(|(idx, boot)| {
                !used_boots[idx]
                    && boot.frames.first().is_some_and(|first_f| {
                        first_f.frame.ticks_ms >= seg_last_ticks
                            && first_f.frame.ticks_ms - seg_last_ticks
                                <= ingest::CONTINUATION_MAX_GAP_MS
                    })
            });

            if let Some(idx) = matched_idx {
                used_boots[idx] = true;
                seg.extend(mem::take(&mut rtc_boots[idx].frames));
                for split in split_monotonic_segments(seg) {
                    raw_epochs.push((split, Vec::new()));
                }
            } else {
                raw_epochs.push((seg, Vec::new()));
            }
        }

        for (idx, boot) in rtc_boots.into_iter().enumerate() {
            if !used_boots[idx] && !boot.frames.is_empty() {
                for split in split_monotonic_segments(boot.frames) {
                    raw_epochs.push((split, Vec::new()));
                }
            }
        }
    }

    let epochs = finalize_epochs(raw_epochs);
    ingest::StitchedLogs { files, epochs }
}

fn finalize_epochs(
    raw_epochs: Vec<(Vec<ingest::StitchedFrame>, Vec<usize>)>,
) -> Vec<ingest::BootEpoch> {
    raw_epochs
        .into_iter()
        .filter(|(frames, _)| !frames.is_empty())
        .enumerate()
        .map(|(idx, (mut frames, extra_file_indices))| {
            frames.sort_by_key(|f| f.frame.ticks_ms);

            let mut source_file_indices: Vec<usize> = frames
                .iter()
                .map(|f| f.source_file_idx)
                .chain(extra_file_indices)
                .collect();
            source_file_indices.sort_unstable();
            source_file_indices.dedup();

            ingest::BootEpoch {
                boot_epoch: idx as u32,
                frames,
                source_file_indices,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::ingest;

    fn encode_frames(frames: &[ingest::RawFrame]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|f| bytemuck::bytes_of(f).iter().copied())
            .collect()
    }

    fn make_frame(ticks_ms: u32, can_id: u32, bus_id: u8) -> ingest::RawFrame {
        ingest::RawFrame::new(ticks_ms, can_id, bus_id, [1, 2, 3, 4, 5, 6, 7, 8])
            .expect("valid test frame")
    }

    #[test]
    fn parses_valid_and_invalid_rtc_filenames() {
        let ts = ingest::stitcher::parse_rtc_filename_ms("log-2026-11-12--14-05-30.log")
            .expect("valid RTC filename");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 11, 12)
            .expect("valid date")
            .and_hms_opt(14, 5, 30)
            .expect("valid time")
            .and_utc()
            .timestamp_millis();
        assert_eq!(ts, expected);

        assert_eq!(ingest::stitcher::parse_rtc_filename_ms("log-0.log"), None);
        assert_eq!(
            ingest::stitcher::parse_rtc_filename_ms("log-2000-01-01--00-00-00.log"),
            None
        );
        assert_eq!(
            ingest::stitcher::parse_rtc_filename_ms("log-2026-13-12--14-05-30.log"),
            None
        );
        assert_eq!(
            ingest::stitcher::parse_rtc_filename_ms("log-2026-02-30--14-05-30.log"),
            None
        );
        assert_eq!(
            ingest::stitcher::parse_rtc_filename_ms("other-2026-11-12--14-05-30.txt"),
            None
        );
    }

    #[test]
    fn raw_frame_round_trips_all_four_buses_and_filters_corrupt_tail() {
        let f0 = make_frame(100, 0x123, 0);
        let f1 = make_frame(200, 0x456, 1);
        let f2 = make_frame(300, 0x1ABC_DEF0, 2);
        let f3 = make_frame(400, 0x7FF, 3);
        let erased_flash = ingest::RawFrame {
            ticks_ms: u32::MAX,
            raw_can_id: u32::MAX,
            payload: [0xFF; 8],
        };

        let mut bytes = encode_frames(&[f0, f1, erased_flash, f2, f3]);
        bytes.extend_from_slice(&[0xAA, 0xBB, 0xCC]);

        let parsed = ingest::stitcher::parse_raw_frames(&bytes, "test.log");
        assert_eq!(parsed, vec![f0, f1, f2, f3]);
        assert_eq!(parsed[0].bus_id(), 0);
        assert_eq!(parsed[1].bus_id(), 1);
        assert_eq!(parsed[2].bus_id(), 2);
        assert_eq!(parsed[2].can_identity(), 0x1ABC_DEF0);
        assert_eq!(parsed[3].bus_id(), 3);
    }

    #[test]
    fn stitches_log_zero_onto_consecutive_rtc_files_deterministically() {
        let log0_bytes = encode_frames(&[make_frame(1_000, 0x10, 0), make_frame(59_500, 0x10, 0)]);
        let rtc1_bytes =
            encode_frames(&[make_frame(60_000, 0x10, 0), make_frame(119_500, 0x10, 0)]);
        let rtc2_bytes =
            encode_frames(&[make_frame(120_000, 0x10, 0), make_frame(179_500, 0x10, 0)]);

        // Pass inputs out of chronological order to verify deterministic sorting.
        let stitched = ingest::stitcher::stitch_logs(&[
            ingest::LogFileInput {
                file_name: "log-2026-04-12--10-02-00.log",
                bytes: &rtc2_bytes,
                mtime_unix_ms: None,
            },
            ingest::LogFileInput {
                file_name: "log-0.log",
                bytes: &log0_bytes,
                mtime_unix_ms: None,
            },
            ingest::LogFileInput {
                file_name: "log-2026-04-12--10-01-00.log",
                bytes: &rtc1_bytes,
                mtime_unix_ms: None,
            },
        ]);

        assert_eq!(stitched.epochs.len(), 1);
        let epoch = &stitched.epochs[0];
        assert_eq!(epoch.boot_epoch, 0);
        let ticks: Vec<u32> = epoch.frames.iter().map(|f| f.frame.ticks_ms).collect();
        assert_eq!(
            ticks,
            vec![1_000, 59_500, 60_000, 119_500, 120_000, 179_500]
        );
        assert_eq!(epoch.source_file_indices, vec![0, 1, 2]);
    }

    #[test]
    fn pairs_multi_boot_log_zero_across_mcu_reboots() {
        let log0_bytes = encode_frames(&[
            make_frame(500, 0x10, 0),
            make_frame(59_000, 0x10, 0),
            // MCU rebooted and appended a second pre-RTC minute to log-0.log.
            make_frame(200, 0x10, 0),
            make_frame(58_500, 0x10, 0),
        ]);
        let boot0_rtc = encode_frames(&[make_frame(60_000, 0x10, 0), make_frame(90_000, 0x10, 0)]);
        let boot1_rtc = encode_frames(&[make_frame(60_000, 0x10, 0), make_frame(85_000, 0x10, 0)]);

        let stitched = ingest::stitcher::stitch_logs(&[
            ingest::LogFileInput {
                file_name: "log-0.log",
                bytes: &log0_bytes,
                mtime_unix_ms: None,
            },
            ingest::LogFileInput {
                file_name: "log-2026-04-12--10-01-00.log",
                bytes: &boot0_rtc,
                mtime_unix_ms: None,
            },
            ingest::LogFileInput {
                file_name: "log-2026-04-12--10-15-00.log",
                bytes: &boot1_rtc,
                mtime_unix_ms: None,
            },
        ]);

        assert_eq!(stitched.epochs.len(), 2);
        let ticks0: Vec<u32> = stitched.epochs[0]
            .frames
            .iter()
            .map(|f| f.frame.ticks_ms)
            .collect();
        let ticks1: Vec<u32> = stitched.epochs[1]
            .frames
            .iter()
            .map(|f| f.frame.ticks_ms)
            .collect();
        assert_eq!(ticks0, vec![500, 59_000, 60_000, 90_000]);
        assert_eq!(ticks1, vec![200, 58_500, 60_000, 85_000]);
        assert_eq!(stitched.epochs[0].boot_epoch, 0);
        assert_eq!(stitched.epochs[1].boot_epoch, 1);
    }

    #[test]
    fn matches_unequal_log_zero_and_rtc_counts_via_continuation_gap() {
        let log0_bytes = encode_frames(&[
            // Short boot that powered off before rotating to an RTC file.
            make_frame(100, 0x10, 0),
            make_frame(12_000, 0x10, 0),
            // Second boot that rotated cleanly into an RTC file at 60_000 ms.
            make_frame(300, 0x10, 0),
            make_frame(59_200, 0x10, 0),
        ]);
        let rtc_bytes = encode_frames(&[make_frame(60_100, 0x10, 0), make_frame(110_000, 0x10, 0)]);

        let stitched = ingest::stitcher::stitch_logs(&[
            ingest::LogFileInput {
                file_name: "log-0.log",
                bytes: &log0_bytes,
                mtime_unix_ms: None,
            },
            ingest::LogFileInput {
                file_name: "log-2026-04-12--11-01-00.log",
                bytes: &rtc_bytes,
                mtime_unix_ms: None,
            },
        ]);

        assert_eq!(stitched.epochs.len(), 2);
        let ticks0: Vec<u32> = stitched.epochs[0]
            .frames
            .iter()
            .map(|f| f.frame.ticks_ms)
            .collect();
        let ticks1: Vec<u32> = stitched.epochs[1]
            .frames
            .iter()
            .map(|f| f.frame.ticks_ms)
            .collect();
        assert_eq!(ticks0, vec![100, 12_000]);
        assert_eq!(ticks1, vec![300, 59_200, 60_100, 110_000]);
    }

    #[test]
    fn splits_forward_tick_discontinuities_beyond_max_jump() {
        let bytes = encode_frames(&[
            make_frame(1_000, 0x10, 0),
            make_frame(2_000, 0x10, 0),
            make_frame(400_000, 0x10, 0),
            make_frame(401_000, 0x10, 0),
        ]);

        let stitched = ingest::stitcher::stitch_logs(&[ingest::LogFileInput {
            file_name: "log-0.log",
            bytes: &bytes,
            mtime_unix_ms: Some(1_700_000_000_000),
        }]);

        assert_eq!(stitched.epochs.len(), 2);
        assert_eq!(stitched.epochs[0].frames.len(), 2);
        assert_eq!(stitched.epochs[1].frames.len(), 2);
    }
}
