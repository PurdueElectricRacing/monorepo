// @generated automatically by Diesel CLI.

diesel::table! {
    annotations (annotation_id) {
        annotation_id -> Text,
        day_id -> Text,
        start_utc_ms -> BigInt,
        end_utc_ms -> Nullable<BigInt>,
        source -> Text,
        category -> Text,
        severity -> Nullable<Text>,
        label -> Text,
        notes -> Text,
        updated_at_ms -> BigInt,
        deleted -> Bool,
    }
}

diesel::table! {
    asset_params (asset_id, param_key) {
        asset_id -> Text,
        param_key -> Text,
        value -> Double,
        unit -> Text,
    }
}

diesel::table! {
    assets (asset_id) {
        asset_id -> Text,
        name -> Text,
        description -> Text,
        updated_at_ms -> BigInt,
        deleted -> Bool,
    }
}

diesel::table! {
    derived_signals (formula_id) {
        formula_id -> Text,
        display_name -> Text,
        category -> Text,
        expression -> Text,
        unit -> Text,
        description -> Text,
        updated_at_ms -> BigInt,
        deleted -> Bool,
    }
}

diesel::table! {
    partitions (partition_id) {
        partition_id -> Text,
        day_id -> Text,
        asset_id -> Text,
        superdbc_hash -> Text,
        boot_epoch -> BigInt,
        start_utc_ms -> BigInt,
        end_utc_ms -> BigInt,
        clock_slope -> Double,
        clock_intercept_ms -> Double,
        clock_confidence -> Text,
        clock_rms_ms -> Double,
    }
}

diesel::table! {
    raw_assets (raw_hash) {
        raw_hash -> Text,
        partition_id -> Text,
        filename -> Text,
        kind -> Text,
        byte_size -> BigInt,
    }
}

diesel::table! {
    superdbc_blobs (sha256) {
        sha256 -> Text,
        schema_version -> Text,
        created_at_ms -> BigInt,
        byte_size -> BigInt,
    }
}

diesel::table! {
    track_days (day_id) {
        day_id -> Text,
        date_iso -> Text,
        title -> Text,
        default_asset_id -> Nullable<Text>,
        notes -> Text,
        updated_at_ms -> BigInt,
    }
}

diesel::joinable!(annotations -> track_days (day_id));
diesel::joinable!(asset_params -> assets (asset_id));
diesel::joinable!(partitions -> assets (asset_id));
diesel::joinable!(partitions -> superdbc_blobs (superdbc_hash));
diesel::joinable!(partitions -> track_days (day_id));
diesel::joinable!(raw_assets -> partitions (partition_id));
diesel::joinable!(track_days -> assets (default_asset_id));

diesel::allow_tables_to_appear_in_same_query!(
    annotations,
    asset_params,
    assets,
    derived_signals,
    partitions,
    raw_assets,
    superdbc_blobs,
    track_days,
);
