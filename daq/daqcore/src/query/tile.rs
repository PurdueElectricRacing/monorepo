use crate::series;
use std::{num, sync};

pub const DEFAULT_MAX_ENTRIES: usize = 1_024;

/// Identifies one cached tile by partition, resolved `"msg.sig"` wire key, and LOD tier.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TileKey {
    pub partition_id: String,
    pub signal_key: String,
    pub lod: series::LodTier,
}

impl TileKey {
    pub fn new(
        partition_id: impl Into<String>,
        signal_key: impl Into<String>,
        lod: series::LodTier,
    ) -> Self {
        Self {
            partition_id: partition_id.into(),
            signal_key: signal_key.into(),
            lod,
        }
    }
}

/// Bounded in-RAM LRU cache of decoded telemetry tiles.
#[derive(Debug)]
pub struct TileCache {
    // None represents a disabled zero-capacity cache because lru::LruCache requires NonZeroUsize.
    inner: Option<lru::LruCache<TileKey, sync::Arc<series::SignalSeries>>>,
}

impl Default for TileCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES)
    }
}

impl TileCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            inner: num::NonZeroUsize::new(max_entries).map(lru::LruCache::new),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.as_ref().map_or(0, lru::LruCache::len)
    }

    pub fn capacity(&self) -> usize {
        self.inner.as_ref().map_or(0, |cache| cache.cap().get())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, key: &TileKey) -> bool {
        self.inner.as_ref().is_some_and(|cache| cache.contains(key))
    }

    /// Look up a cached tile without updating its recency.
    pub fn peek(&self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.as_ref()?.peek(key).map(sync::Arc::clone)
    }

    /// Look up a cached tile and mark it as most recently used.
    pub fn get(&mut self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.as_mut()?.get(key).map(sync::Arc::clone)
    }

    /// Insert or replace a cached tile, evicting the least recently used entry when full.
    pub fn insert(&mut self, key: TileKey, value: sync::Arc<series::SignalSeries>) {
        if let Some(cache) = self.inner.as_mut() {
            cache.put(key, value);
        }
    }

    pub fn remove(&mut self, key: &TileKey) -> Option<sync::Arc<series::SignalSeries>> {
        self.inner.as_mut()?.pop(key)
    }

    pub fn invalidate_partition(&mut self, partition_id: &str) {
        let Some(cache) = self.inner.as_mut() else {
            return;
        };
        let keys: Vec<TileKey> = cache
            .iter()
            .filter(|(key, _)| key.partition_id == partition_id)
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            cache.pop(&key);
        }
    }

    pub fn clear(&mut self) {
        if let Some(cache) = self.inner.as_mut() {
            cache.clear();
        }
    }
}
