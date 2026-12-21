use crate::ingest;
use chrono::Datelike as _;
use std::mem;

/// PER26 `sd_card.c` 1-minute rotation period before `log-0.log` switches to an RTC-named file.
const LOG_ROTATION_PERIOD_MS: u32 = 60_000;
/// Maximum filename timestamp delta across consecutive 1-minute RTC files of the same boot.
const RTC_ROTATION_MAX_GAP_MS: i64 = 90_000;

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

/// Stitch PER26 `.log` captures into contiguous MCU boot epochs.
///
/// On cold boots before GPS sets the STM32 RTC, PER26 `sd_card.c` appends the first 60-second
/// window to `log-0.log` (`FA_OPEN_APPEND`) and then rotates into `log-20YY-MM-DD--HH-MM-SS.log`
/// files once per minute.
pub fn stitch_logs(inputs: &[ingest::LogFileInput<'_>]) -> ingest::StitchedLogs {
    let mut ordered: Vec<&ingest::LogFileInput<'_>> = inputs.iter().collect();
    ordered.sort_by_key(|input| {
        let (dir, base) = split_dir_and_name(input.file_name);
        (dir, base != "log-0.log", base, input.file_name)
    });

    let mut files = Vec::with_capacity(ordered.len());
    let mut raw_epochs: Vec<Vec<ingest::StitchedFrame>> = Vec::new();

    for dir_group in ordered
        .chunk_by(|a, b| split_dir_and_name(a.file_name).0 == split_dir_and_name(b.file_name).0)
    {
        raw_epochs.extend(stitch_directory_group(dir_group, &mut files));
    }

    let epochs = raw_epochs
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

fn stitch_directory_group(
    group: &[&ingest::LogFileInput<'_>],
    files: &mut Vec<ingest::SourceFileMeta>,
) -> Vec<Vec<ingest::StitchedFrame>> {
    let mut pre_rtc_epochs: Vec<Vec<ingest::StitchedFrame>> = Vec::new();
    let mut stream_epochs: Vec<(Vec<ingest::StitchedFrame>, bool)> = Vec::new();
    let mut prev_stream_tail: Option<(usize, Option<i64>)> = None;

    for input in group {
        let file_idx = files.len();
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
        let segments = split_monotonic_segments(file_frames);

        let (_, base_name) = split_dir_and_name(input.file_name);
        if base_name == "log-0.log" {
            pre_rtc_epochs.extend(segments);
            continue;
        }

        let rtc_ms = parse_rtc_filename_ms(base_name);
        let mut seg_iter = segments.into_iter();
        let Some(first_seg) = seg_iter.next() else {
            prev_stream_tail = None;
            continue;
        };

        let first_ticks = first_seg[0].frame.ticks_ms;
        let continued_prev = prev_stream_tail.and_then(|(ep_idx, prev_rtc_ms)| {
            let rtc_adjacent = match (prev_rtc_ms, rtc_ms) {
                (Some(prev), Some(curr)) => curr >= prev && curr - prev <= RTC_ROTATION_MAX_GAP_MS,
                _ => true,
            };
            let last_ticks = stream_epochs[ep_idx].0.last()?.frame.ticks_ms;
            let tick_adjacent = first_ticks
                .checked_sub(last_ticks)
                .is_some_and(|gap| gap <= ingest::CONTINUATION_MAX_GAP_MS);
            (rtc_adjacent && tick_adjacent).then_some(ep_idx)
        });

        let mut last_ep_idx = if let Some(ep_idx) = continued_prev {
            stream_epochs[ep_idx].0.extend(first_seg);
            stream_epochs[ep_idx].1 |= rtc_ms.is_some();
            ep_idx
        } else {
            stream_epochs.push((first_seg, rtc_ms.is_some()));
            stream_epochs.len() - 1
        };

        for seg in seg_iter {
            stream_epochs.push((seg, false));
            last_ep_idx = stream_epochs.len() - 1;
        }
        prev_stream_tail = Some((last_ep_idx, rtc_ms));
    }

    // Only `log-0.log` segments that actually ran to the 60s file-rotation boundary can
    // continue into an RTC-named `log-20YY-MM-DD--HH-MM-SS.log` chain from the same boot.
    let min_rotation_ticks = LOG_ROTATION_PERIOD_MS.saturating_sub(ingest::CONTINUATION_MAX_GAP_MS);
    let min_rotation_span = LOG_ROTATION_PERIOD_MS / 2;
    let eligible: Vec<(usize, u32)> = pre_rtc_epochs
        .iter()
        .enumerate()
        .filter_map(|(idx, ep)| {
            let first_ticks = ep.first()?.frame.ticks_ms;
            let last_ticks = ep.last()?.frame.ticks_ms;
            let reached_rotation = last_ticks >= min_rotation_ticks
                && last_ticks.saturating_sub(first_ticks) >= min_rotation_span;
            reached_rotation.then_some((idx, last_ticks))
        })
        .collect();
    let tails: Vec<u32> = eligible.iter().map(|&(_, t)| t).collect();
    let heads: Vec<Option<u32>> = stream_epochs
        .iter()
        .map(|(ep, can_bridge)| {
            if *can_bridge {
                ep.first().map(|f| f.frame.ticks_ms)
            } else {
                None
            }
        })
        .collect();
    let matches = align_continuations(&tails, &heads);

    let mut merged = Vec::with_capacity(pre_rtc_epochs.len() + stream_epochs.len());
    let mut cursor = 0;
    for (inc_idx, (stream_ep, _)) in stream_epochs.into_iter().enumerate() {
        if let Some(elig_pos) = matches[inc_idx] {
            let target_idx = eligible[elig_pos].0;
            for unmerged in &mut pre_rtc_epochs[cursor..target_idx] {
                merged.push(mem::take(unmerged));
            }
            let mut combined = mem::take(&mut pre_rtc_epochs[target_idx]);
            combined.extend(stream_ep);
            merged.push(combined);
            cursor = target_idx + 1;
        } else {
            let next_target = matches[inc_idx + 1..]
                .iter()
                .flatten()
                .next()
                .map_or(pre_rtc_epochs.len(), |&pos| eligible[pos].0);
            for unmerged in &mut pre_rtc_epochs[cursor..next_target] {
                merged.push(mem::take(unmerged));
            }
            cursor = next_target;
            merged.push(stream_ep);
        }
    }
    for unmerged in &mut pre_rtc_epochs[cursor..] {
        merged.push(mem::take(unmerged));
    }
    merged
}

/// Order-preserving sequence alignment matching RTC continuation `heads` onto `log-0.log` `tails`,
/// maximizing matched count first and minimizing total tick gap second.
fn align_continuations(tails: &[u32], heads: &[Option<u32>]) -> Vec<Option<usize>> {
    let (m, n) = (tails.len(), heads.len());
    if m == 0 || n == 0 {
        return vec![None; n];
    }

    let mut dp = vec![vec![(0usize, 0i64); m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let mut best = dp[i][j + 1].max(dp[i + 1][j]);
            if let Some(gap) = heads[i]
                .and_then(|h| h.checked_sub(tails[j]))
                .filter(|&g| g <= ingest::CONTINUATION_MAX_GAP_MS)
            {
                let (sub_count, sub_neg_gap) = dp[i + 1][j + 1];
                let candidate = (sub_count + 1, sub_neg_gap - i64::from(gap));
                if candidate >= best {
                    best = candidate;
                }
            }
            dp[i][j] = best;
        }
    }

    let mut matches = vec![None; n];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if let Some(gap) = heads[i]
            .and_then(|h| h.checked_sub(tails[j]))
            .filter(|&g| g <= ingest::CONTINUATION_MAX_GAP_MS)
        {
            let (sub_count, sub_neg_gap) = dp[i + 1][j + 1];
            if (sub_count + 1, sub_neg_gap - i64::from(gap)) == dp[i][j] {
                matches[i] = Some(j);
                i += 1;
                j += 1;
                continue;
            }
        }
        if dp[i + 1][j] == dp[i][j] {
            i += 1;
        } else {
            j += 1;
        }
    }

    matches
}

fn split_dir_and_name(path: &str) -> (&str, &str) {
    match path.rfind(['/', '\\']) {
        Some(pos) => (&path[..pos], &path[pos + 1..]),
        None => ("", path),
    }
}

fn parse_rtc_filename_ms(base_name: &str) -> Option<i64> {
    if base_name.len() != "log-2000-00-00--00-00-00.log".len() || base_name.contains(' ') {
        return None;
    }
    let naive = chrono::NaiveDateTime::parse_from_str(base_name, "log-%Y-%m-%d--%H-%M-%S.log")
        .ok()
        .filter(|dt| {
            (ingest::MIN_VALID_LOG_YEAR..=ingest::MAX_VALID_LOG_YEAR).contains(&dt.year())
        })?;
    Some(naive.and_utc().timestamp_millis())
}
