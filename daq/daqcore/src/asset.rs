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

#[cfg(test)]
mod tests {
    use crate::asset;
    use std::collections::BTreeMap;

    #[test]
    fn sparse_testbench_asset_omits_vehicle_params() {
        let bench = asset::Asset::new("thermals_bench", "Thermals Testbench");
        assert_eq!(bench.asset_id, "thermals_bench");
        assert_eq!(bench.name, "Thermals Testbench");
        assert!(bench.params.is_empty());
        assert_eq!(bench.param("wheelbase_m"), None);
        assert_eq!(bench.param_value("cda"), None);
    }

    #[test]
    fn car_asset_param_lookup_and_json_round_trip() {
        let mut params = BTreeMap::new();
        params.insert("mass_kg".to_string(), asset::ParamValue::new(245.0, "kg"));
        params.insert(
            "wheelbase_m".to_string(),
            asset::ParamValue::new(1.535, "m"),
        );

        let car = asset::Asset {
            asset_id: "per27".to_string(),
            name: "PER27".to_string(),
            params,
        };

        assert_eq!(car.param_value("mass_kg"), Some(245.0));
        assert_eq!(
            car.param("wheelbase_m"),
            Some(&asset::ParamValue::new(1.535, "m"))
        );
        assert_eq!(car.param("front_track_m"), None);

        let json = serde_json::to_string(&car).expect("serialize Asset to JSON");
        let decoded: asset::Asset =
            serde_json::from_str(&json).expect("deserialize Asset from JSON");
        assert_eq!(decoded, car);
    }

    #[test]
    fn json_without_params_field_defaults_to_empty_map() {
        let json = r#"{"asset_id":"hitl_rack","name":"HITL Rack"}"#;
        let decoded: asset::Asset =
            serde_json::from_str(json).expect("deserialize sparse Asset JSON");
        assert_eq!(decoded, asset::Asset::new("hitl_rack", "HITL Rack"));
    }

    #[test]
    fn asset_postcard_round_trip() {
        let mut hitl = asset::Asset::new("hitl_rack", "HITL Rack");
        hitl.params.insert(
            "lv_nominal_v".to_string(),
            asset::ParamValue::new(24.0, "V"),
        );

        let bytes = postcard::to_allocvec(&hitl).expect("serialize Asset with postcard");
        let decoded: asset::Asset =
            postcard::from_bytes(&bytes).expect("deserialize Asset with postcard");
        assert_eq!(decoded, hitl);
    }
}
