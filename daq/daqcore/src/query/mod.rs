pub mod tile_cache;

use crate::series;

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
