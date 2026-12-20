use crate::ingest;
use std::{cmp, mem};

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

/// Firmware opens rotated files with `FA_OPEN_APPEND`, so numbered `log-<n>.log` files can hold
/// segments from multiple boots in chronological boot order, while timestamped files form a single
/// chronological stream.
pub fn stitch_logs(inputs: &[ingest::LogFileInput<'_>]) -> ingest::StitchedLogs {
    let mut ordered: Vec<&ingest::LogFileInput<'_>> = inputs.iter().collect();
    ordered.sort_by(|a, b| compare_log_names(a.file_name, b.file_name));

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
    let mut numbered_epochs: Vec<(u64, Vec<ingest::StitchedFrame>)> = Vec::new();
    let mut stream_epochs: Vec<Vec<ingest::StitchedFrame>> = Vec::new();
    let mut prev_stream_tail: Option<usize> = None;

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

        if let Some(num_idx) = numbered_log_index(input.file_name) {
            let eligible: Vec<usize> = if let Some(prev_num) = num_idx.checked_sub(1) {
                numbered_epochs
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, (last_num, _))| (*last_num == prev_num).then_some(idx))
                    .collect()
            } else {
                Vec::new()
            };
            numbered_epochs = extend_aligned_epochs(numbered_epochs, &eligible, segments, num_idx);
        } else {
            let mut seg_iter = segments.into_iter();
            let Some(first_seg) = seg_iter.next() else {
                prev_stream_tail = None;
                continue;
            };

            let first_ticks = first_seg[0].frame.ticks_ms;
            let continued_prev = prev_stream_tail.filter(|&ep_idx| {
                stream_epochs[ep_idx].last().is_some_and(|last| {
                    first_ticks
                        .checked_sub(last.frame.ticks_ms)
                        .is_some_and(|gap| gap <= ingest::CONTINUATION_MAX_GAP_MS)
                })
            });

            let mut last_ep_idx = if let Some(ep_idx) = continued_prev {
                stream_epochs[ep_idx].extend(first_seg);
                ep_idx
            } else {
                stream_epochs.push(first_seg);
                stream_epochs.len() - 1
            };

            for seg in seg_iter {
                stream_epochs.push(seg);
                last_ep_idx = stream_epochs.len() - 1;
            }
            prev_stream_tail = Some(last_ep_idx);
        }
    }

    let all_numbered: Vec<usize> = (0..numbered_epochs.len()).collect();
    extend_aligned_epochs(numbered_epochs, &all_numbered, stream_epochs, 0)
        .into_iter()
        .map(|(_, frames)| frames)
        .collect()
}

fn extend_aligned_epochs<T: Copy>(
    mut epochs: Vec<(T, Vec<ingest::StitchedFrame>)>,
    eligible: &[usize],
    incoming: Vec<Vec<ingest::StitchedFrame>>,
    incoming_tag: T,
) -> Vec<(T, Vec<ingest::StitchedFrame>)> {
    let eligible_pairs: Vec<(usize, u32)> = eligible
        .iter()
        .filter_map(|&idx| epochs[idx].1.last().map(|f| (idx, f.frame.ticks_ms)))
        .collect();
    let tails: Vec<u32> = eligible_pairs.iter().map(|&(_, t)| t).collect();

    let incoming: Vec<Vec<ingest::StitchedFrame>> =
        incoming.into_iter().filter(|seg| !seg.is_empty()).collect();
    let heads: Vec<u32> = incoming.iter().map(|seg| seg[0].frame.ticks_ms).collect();
    let matches = align_continuations(&tails, &heads);

    let mut merged = Vec::with_capacity(epochs.len() + incoming.len());
    let mut cursor = 0;
    for (seg, matched) in incoming.into_iter().zip(matches) {
        if let Some(elig_pos) = matched {
            let target_idx = eligible_pairs[elig_pos].0;
            for unmerged in &mut epochs[cursor..target_idx] {
                merged.push((unmerged.0, mem::take(&mut unmerged.1)));
            }
            let mut combined = mem::take(&mut epochs[target_idx].1);
            combined.extend(seg);
            merged.push((incoming_tag, combined));
            cursor = target_idx + 1;
        } else {
            merged.push((incoming_tag, seg));
        }
    }
    for unmerged in &mut epochs[cursor..] {
        merged.push((unmerged.0, mem::take(&mut unmerged.1)));
    }
    merged
}

/// Order-preserving sequence alignment matching continuation `heads` onto earlier epoch `tails`,
/// maximizing matched count first and minimizing total tick gap second.
fn align_continuations(tails: &[u32], heads: &[u32]) -> Vec<Option<usize>> {
    let (m, n) = (tails.len(), heads.len());
    if m == 0 || n == 0 {
        return vec![None; n];
    }

    let mut dp = vec![vec![(0usize, 0i64); m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let mut best = dp[i][j + 1].max(dp[i + 1][j]);
            if let Some(gap) = heads[i]
                .checked_sub(tails[j])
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
            .checked_sub(tails[j])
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

fn numbered_log_index(file_name: &str) -> Option<u64> {
    let (_, base) = split_dir_and_name(file_name);
    let digits = base.strip_prefix("log-")?.strip_suffix(".log")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn compare_log_names(a: &str, b: &str) -> cmp::Ordering {
    let (dir_a, base_a) = split_dir_and_name(a);
    let (dir_b, base_b) = split_dir_and_name(b);
    dir_a
        .cmp(dir_b)
        .then_with(
            || match (numbered_log_index(base_a), numbered_log_index(base_b)) {
                (Some(ai), Some(bi)) => ai.cmp(&bi),
                (Some(_), None) => cmp::Ordering::Less,
                (None, Some(_)) => cmp::Ordering::Greater,
                (None, None) => natural_cmp(base_a, base_b),
            },
        )
        .then_with(|| natural_cmp(a, b))
}

/// Natural order so `log-0.log < log-2.log < log-10.log < log-2026-...`.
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
