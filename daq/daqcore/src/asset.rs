//! Sparse physical-asset definitions for vehicles, testbenches, and HITL racks.

use std::collections::BTreeMap;

/// Physical constant bound to an asset, paired with its display unit.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ParamValue {
    pub value: f64,
    pub unit: String,
}

impl ParamValue {
    pub fn new(value: f64, unit: impl Into<String>) -> Self {
        Self {
            value,
            unit: unit.into(),
        }
    }
}

/// Telemetry data source with sparse, optional physical parameters.
///
/// Cars, testbenches, and HITL racks share this representation without requiring
/// placeholder constants; formulas that reference absent keys fold cleanly.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Asset {
    pub asset_id: String,
    pub name: String,
    #[serde(default)]
    pub params: BTreeMap<String, ParamValue>,
}

impl Asset {
    pub fn new(asset_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            asset_id: asset_id.into(),
            name: name.into(),
            params: BTreeMap::new(),
        }
    }

    /// Look up a named parameter, returning None when omitted on this asset.
    pub fn param(&self, key: &str) -> Option<&ParamValue> {
        self.params.get(key)
    }

    /// Look up the numeric value of a named parameter, returning None when omitted.
    pub fn param_value(&self, key: &str) -> Option<f64> {
        self.params.get(key).map(|param| param.value)
    }
}
