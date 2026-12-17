use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::*;

fn cargo_manifest(crate_name: &str) -> crate::feature_sync::cargo_manifest::CargoManifestInfo {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(crate_name)
        .join("Cargo.toml");
    crate::feature_sync::cargo_manifest::read_cargo_manifest_info(&path).unwrap()
}

fn cargo_feature_names(crate_name: &str) -> BTreeSet<String> {
    cargo_manifest(crate_name).features.into_keys().collect()
}

fn cargo_feature_entries(crate_name: &str, feature: &str) -> Vec<String> {
    cargo_manifest(crate_name)
        .features
        .remove(feature)
        .unwrap_or_else(|| panic!("{crate_name} must declare feature {feature}"))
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
include!("tests_package_ffi.rs");
