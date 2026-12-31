const DEFAULT_STALENESS_MS: i64 = 250;
const MAX_INFERRED_STALENESS_MS: i64 = 5_000;

/// Scale staleness tolerance up for low-rate signals (e.g. 1 Hz thermals vs 50 Hz IMU)
/// while still rejecting long dropouts.
pub fn infer_staleness_ms(points: &[(i64, f64)]) -> i64 {
    let mut deltas: Vec<i64> = points
        .windows(2)
        .map(|pair| pair[1].0.saturating_sub(pair[0].0))
        .filter(|&dt| dt > 0)
        .collect();
    if deltas.is_empty() {
        return DEFAULT_STALENESS_MS;
    }
    deltas.sort_unstable();
    let median_dt = deltas[(deltas.len() - 1) / 2];
    DEFAULT_STALENESS_MS.max(median_dt.saturating_mul(3).min(MAX_INFERRED_STALENESS_MS))
}

pub fn align_pair(
    a: &[(i64, f64)],
    b: &[(i64, f64)],
    min_staleness_ms: i64,
) -> Vec<(i64, f64, f64)> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }

    let mut grid = Vec::with_capacity(a.len() + b.len());
    grid.extend(a.iter().map(|&(t, _)| t));
    grid.extend(b.iter().map(|&(t, _)| t));
    grid.sort_unstable();
    grid.dedup();

    let a_resampled = resample_linear(a, &grid, infer_staleness_ms(a).max(min_staleness_ms));
    let b_resampled = resample_linear(b, &grid, infer_staleness_ms(b).max(min_staleness_ms));

    grid.into_iter()
        .zip(a_resampled)
        .zip(b_resampled)
        .filter_map(|((utc_ms, va), vb)| Some((utc_ms, va?, vb?)))
        .collect()
}

pub fn resample_linear(points: &[(i64, f64)], grid: &[i64], staleness_ms: i64) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(grid.len());
    if points.is_empty() {
        out.resize(grid.len(), None);
        return out;
    }

    let mut cursor = 0usize;
    for &target_ms in grid {
        while cursor + 1 < points.len() && points[cursor + 1].0 <= target_ms {
            cursor += 1;
        }
        let (t0, v0) = points[cursor];
        if t0 == target_ms {
            out.push(Some(v0));
            continue;
        }
        if target_ms < t0 {
            out.push(None);
            continue;
        }
        let Some(&(t1, v1)) = points.get(cursor + 1) else {
            out.push(None);
            continue;
        };
        let dt = t1.saturating_sub(t0);
        if dt <= 0 || dt > staleness_ms {
            out.push(None);
            continue;
        }
        let alpha = (target_ms - t0) as f64 / dt as f64;
        out.push(Some(v0 + alpha * (v1 - v0)));
    }
    out
}
