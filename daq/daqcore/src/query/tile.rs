use crate::series;
use std::{num, sync};

/// Identifies one cached tile by partition, resolved `"msg.sig"` wire key, and LOD tier.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TileKey {
    pub partition_id: String,
    pub signal_key: String,
    pub lod: series::LodTier,
}

/// Bounded in-RAM LRU cache of decoded telemetry tiles.
#[derive(Debug)]
pub struct TileCache {
    inner: lru::LruCache<TileKey, sync::Arc<series::SignalSeries>>,
}

impl TileCache {
    pub fn new(max_entries: num::NonZeroUsize) -> Self {
        Self {
            inner: lru::LruCache::new(max_entries),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn capacity(&self) -> usize {
        self.inner.cap().get()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn contains(&self, key: &TileKey) -> bool {
        self.inner.contains(key)
    }

    /// Look up a cached tile without updating its recency.
    pub fn peek(&self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.peek(key).map(sync::Arc::clone)
    }

    /// Look up a cached tile and mark it as most recently used.
    pub fn get(&mut self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.get(key).map(sync::Arc::clone)
    }

    /// Insert or replace a cached tile, evicting the least recently used entry when full.
    pub fn insert(&mut self, key: TileKey, value: sync::Arc<series::SignalSeries>) {
        self.inner.put(key, value);
    }

    pub fn remove(&mut self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.pop(key)
    }

    pub fn invalidate_partition(&mut self, partition_id: &str) {
        let keys: Vec<TileKey> = self
            .inner
            .iter()
            .filter(|(key, _)| key.partition_id == partition_id)
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            self.inner.pop(&key);
        }
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }
}
