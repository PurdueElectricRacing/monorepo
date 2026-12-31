use crate::{asset, query, series, superdbc};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    num,
};

/// In-RAM telemetry query planner and stitcher backed by TileCache, SuperDBCs, and Assets.
#[derive(Debug)]
pub struct QueryEngine {
    pub tile_cache: query::tile::TileCache,
    pub superdbcs: HashMap<String, superdbc::database::Database>,
    pub assets: BTreeMap<String, asset::Asset>,
}

impl QueryEngine {
    pub fn new(max_tile_entries: num::NonZeroUsize) -> Self {
        Self {
            tile_cache: query::tile::TileCache::new(max_tile_entries),
            superdbcs: HashMap::new(),
            assets: BTreeMap::new(),
        }
    }

    /// Resolve a raw or canonical signal reference to its `"msg.sig"` wire key for one SuperDBC.
    pub fn resolve_signal_key(
        &self,
        superdbc_hash: &str,
        signal: &query::SignalRef,
    ) -> Option<String> {
        match signal {
            query::SignalRef::Raw(raw_name) => Some(raw_name.clone()),
            query::SignalRef::Canonical(canonical) => self
                .superdbcs
                .get(superdbc_hash)?
                .resolve_canonical(canonical)
                .map(str::to_owned),
        }
    }

    /// Stitch cached tiles across overlapping partitions and report any cache misses to fetch.
    pub fn query(
        &mut self,
        partitions: &[query::PartitionDescriptor],
        request: &query::QueryRequest<'_>,
    ) -> query::QueryResult {
        let lod = match request.lod {
            query::LodSelection::Auto => series::LodTier::for_span_ms(
                request.end_utc_ms.saturating_sub(request.start_utc_ms),
            ),
            query::LodSelection::Forced(tier) => tier,
        };

        if request.end_utc_ms < request.start_utc_ms {
            return query::QueryResult {
                lod,
                series: None,
                missing_tiles: Vec::new(),
                unresolved_partitions: Vec::new(),
            };
        }

        let mut overlapping: Vec<&query::PartitionDescriptor> = partitions
            .iter()
            .filter(|part| {
                part.end_utc_ms >= request.start_utc_ms && part.start_utc_ms <= request.end_utc_ms
            })
            .collect();
        overlapping.sort_by(|a, b| {
            a.start_utc_ms
                .cmp(&b.start_utc_ms)
                .then_with(|| a.partition_id.cmp(&b.partition_id))
        });

        let mut stitched: Option<series::SignalSeries> = None;
        let mut missing_tiles = Vec::new();
        let mut seen_missing = HashSet::new();
        let mut unresolved_partitions = Vec::new();

        for part in overlapping {
            let Some(signal_key) = self.resolve_signal_key(&part.superdbc_hash, request.signal)
            else {
                unresolved_partitions.push(part.partition_id.clone());
                continue;
            };

            let tile_key = query::tile::TileKey {
                partition_id: part.partition_id.clone(),
                signal_key,
                lod,
            };
            if let Some(tile) = self.tile_cache.get(&tile_key) {
                if !append_clipped(
                    &mut stitched,
                    tile,
                    request.start_utc_ms,
                    request.end_utc_ms,
                ) {
                    unresolved_partitions.push(part.partition_id.clone());
                }
            } else if seen_missing.insert(tile_key.clone()) {
                missing_tiles.push(tile_key);
            }
        }

        query::QueryResult {
            lod,
            series: stitched,
            missing_tiles,
            unresolved_partitions,
        }
    }
}

fn append_clipped(
    stitched: &mut Option<series::SignalSeries>,
    tile: &series::SignalSeries,
    start_utc_ms: i64,
    end_utc_ms: i64,
) -> bool {
    match tile {
        series::SignalSeries::Raw(samples) => {
            let lo = samples.partition_point(|sample| sample.utc_ms < start_utc_ms);
            let hi = samples.partition_point(|sample| sample.utc_ms <= end_utc_ms);
            if lo >= hi {
                return true;
            }
            match stitched {
                None => *stitched = Some(series::SignalSeries::Raw(samples[lo..hi].to_vec())),
                Some(series::SignalSeries::Raw(dst)) => dst.extend_from_slice(&samples[lo..hi]),
                Some(_) => return false,
            }
        }
        series::SignalSeries::Envelope(buckets) => {
            let lo = buckets.partition_point(|bucket| bucket.bucket_utc_ms < start_utc_ms);
            let hi = buckets.partition_point(|bucket| bucket.bucket_utc_ms <= end_utc_ms);
            if lo >= hi {
                return true;
            }
            match stitched {
                None => *stitched = Some(series::SignalSeries::Envelope(buckets[lo..hi].to_vec())),
                Some(series::SignalSeries::Envelope(dst)) => {
                    dst.extend_from_slice(&buckets[lo..hi]);
                }
                Some(_) => return false,
            }
        }
        series::SignalSeries::Discrete(intervals) => {
            let first = intervals.partition_point(|interval| interval.end_utc_ms < start_utc_ms);
            let has_overlap = intervals[first..]
                .iter()
                .take_while(|interval| interval.start_utc_ms <= end_utc_ms)
                .any(|interval| interval.end_utc_ms >= start_utc_ms);
            if !has_overlap {
                return true;
            }
            let dst = stitched.get_or_insert_with(|| series::SignalSeries::Discrete(Vec::new()));
            let series::SignalSeries::Discrete(dst) = dst else {
                return false;
            };
            for interval in &intervals[first..] {
                if interval.start_utc_ms > end_utc_ms {
                    break;
                }
                if interval.end_utc_ms >= start_utc_ms {
                    dst.push(interval.clone());
                }
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use crate::{query, series};
    use std::{num, slice};

    #[test]
    fn discrete_and_full_res_tiles_do_not_collide_in_cache() {
        let mut engine = query::engine::QueryEngine::new(num::NonZeroUsize::new(8).unwrap());
        let part = query::PartitionDescriptor {
            partition_id: "p1".to_owned(),
            asset_id: "per27".to_owned(),
            superdbc_hash: "0".repeat(64),
            start_utc_ms: 0,
            end_utc_ms: 10_000,
        };

        engine.tile_cache.insert(
            query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: "main_hb.car_state".to_owned(),
                lod: series::LodTier::FullRes,
            },
            series::SignalSeries::Raw(vec![series::RawSample {
                utc_ms: 1_000,
                value: 2.0,
            }]),
        );
        engine.tile_cache.insert(
            query::tile::TileKey {
                partition_id: "p1".to_owned(),
                signal_key: "main_hb.car_state".to_owned(),
                lod: series::LodTier::Discrete,
            },
            series::SignalSeries::Discrete(vec![series::DiscreteInterval {
                start_utc_ms: 0,
                end_utc_ms: 5_000,
                raw_int: 2,
                label: "DRIVING".to_owned(),
            }]),
        );

        let sig = query::SignalRef::Raw("main_hb.car_state".to_owned());
        let raw_res = engine.query(
            slice::from_ref(&part),
            &query::QueryRequest {
                signal: &sig,
                start_utc_ms: 0,
                end_utc_ms: 10_000,
                lod: query::LodSelection::Forced(series::LodTier::FullRes),
            },
        );
        let discrete_res = engine.query(
            slice::from_ref(&part),
            &query::QueryRequest {
                signal: &sig,
                start_utc_ms: 0,
                end_utc_ms: 10_000,
                lod: query::LodSelection::Forced(series::LodTier::Discrete),
            },
        );

        assert!(matches!(raw_res.series, Some(series::SignalSeries::Raw(_))));
        assert!(matches!(
            discrete_res.series,
            Some(series::SignalSeries::Discrete(ref ivs)) if ivs.len() == 1 && ivs[0].label == "DRIVING"
        ));
    }
}
