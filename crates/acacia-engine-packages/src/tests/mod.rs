use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::*;

const ACACIA_EDITOR_CARGO_TOML: &str = include_str!("../../../acacia-editor/Cargo.toml");
const ACACIA_EDITOR_MANIFEST_CARGO_TOML: &str =
    include_str!("../../../acacia-editor-manifest/Cargo.toml");
const ACACIA_EDITOR_RUNTIME_CARGO_TOML: &str =
    include_str!("../../../acacia-editor-runtime/Cargo.toml");
const ACACIA_EDITOR_HOST_CARGO_TOML: &str = include_str!("../../../acacia-editor-host/Cargo.toml");
const ACACIA_EDITOR_APP_CARGO_TOML: &str = include_str!("../../../acacia-editor-app/Cargo.toml");
const ACACIA_EDITOR_UI_CARGO_TOML: &str =
    include_str!("../../../acacia-editor-app/assets/scripts/rust/Cargo.toml");
const ACACIA_IMPORT_CARGO_TOML: &str = include_str!("../../../acacia-import/Cargo.toml");
const ACACIA_RUNTIME_CARGO_TOML: &str = include_str!("../../../acacia-runtime/Cargo.toml");
const ACACIA_SCRIPTING_CARGO_TOML: &str = include_str!("../../../acacia-script-cs/Cargo.toml");
const ACACIA_TILEMAP_CARGO_TOML: &str = include_str!("../../../acacia-tilemap/Cargo.toml");
const ACACIA_TILEMAP_FFI_CARGO_TOML: &str = include_str!("../../../acacia-tilemap-ffi/Cargo.toml");
const ACACIA_TILEMAP3D_FFI_CARGO_TOML: &str =
    include_str!("../../../acacia-tilemap3d-ffi/Cargo.toml");

fn cargo_feature_names(manifest: &str) -> BTreeSet<String> {
    let manifest = toml::from_str::<toml::Value>(manifest).unwrap();
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn cargo_feature_entries(manifest: &str, feature: &str) -> Vec<String> {
    let manifest = toml::from_str::<toml::Value>(manifest).unwrap();
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .and_then(|features| features.get(feature))
        .and_then(toml::Value::as_array)
        .unwrap_or_else(|| panic!("missing feature {feature}"))
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("feature {feature} contains non-string entry"))
                .to_string()
        })
        .collect()
}

fn catalog_runtime_features() -> BTreeSet<&'static str> {
    catalog()
        .iter()
        .flat_map(|spec| spec.runtime_features.iter().copied())
        .collect()
}

fn catalog_server_runtime_features() -> BTreeSet<&'static str> {
    catalog()
        .iter()
        .flat_map(|spec| spec.server_runtime_features.iter().copied())
        .collect()
}

fn catalog_features(context: CargoFeatureContext) -> BTreeSet<&'static str> {
    catalog()
        .iter()
        .flat_map(|spec| cargo_features_for_package(context, spec.id).iter().copied())
        .collect()
}

include!("tests_resolution.rs");
include!("tests_manifest_features.rs");
include!("tests_requested_roots.rs");
include!("tests_catalog.rs");
include!("tests_terrain.rs");
include!("tests_tilemap.rs");
