//! Crate-to-assembly mapping and catalog-derived feature sets for Rust crates
//! whose `pub mod script` participates in the Rust <-> C# twin check.
//!
//! Any crate without a `pub mod script` contributes nothing to the twin list.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acacia_engine_packages::cargo_workspace::{CargoWorkspace, FeatureSelection};
use acacia_engine_packages::{CargoFeatureContext, generated_cargo_features_for_context};

/// Target C# assembly for a Rust workspace crate's `pub mod script` exports.
///
/// Only crates that target `Acacia.Editor` or `Acacia.Testing` need explicit
/// entries; every other crate maps to `Acacia.Engine`.
const TARGET_ASSEMBLY_MAP: &[(&str, &str)] = &[
    ("acacia-editor-rs", "Acacia.Editor"),
    ("acacia-editor", "Acacia.Editor"),
    ("acacia-editor-host", "Acacia.Editor"),
    ("acacia-test", "Acacia.Testing"),
    ("acacia-test-derive", "Acacia.Testing"),
];

/// Portable game capability features enabled on `acacia-runtime` alongside the
/// package catalog's runtime features when deriving per-crate features.
const RUNTIME_CAPABILITY_FEATURES: &[&str] = &[
    "profiler",
    "input-maps",
    "node-references",
    "audio-analysis",
    "audio-convolution",
    "audio-hrtf",
    "dimension-2d",
    "dimension-3d",
];

/// Portable features enabled on the `acacia` facade alongside the package
/// catalog's facade features when deriving per-crate features.
const FACADE_CAPABILITY_FEATURES: &[&str] = &[
    "std",
    "script",
    "editor",
    "editor-assets",
    "profiler",
    "dimension-2d",
    "dimension-3d",
    "audio-analysis",
];

/// Host-only OS or audio backend features omitted when running
/// `cargo-public-api` so the inventory stays portable across hosts.
const HOST_ONLY_FEATURES: &[&str] = &[
    "accessibility",
    "asio",
    "editor-native-dialogs",
    "gilrs",
    "jack",
    "pipewire",
    "pulseaudio",
    "rfd",
    "send_wrapper",
    "wayland",
    "wayland-decorations",
    "web-worklet",
    "x11",
];

/// Test-only crates with `pub mod script` that are not reachable from
/// `acacia-runtime` or `acacia`, each with the features its script module
/// needs. Each resolves through the workspace like the game roots, so a crate
/// it re-exports from is listed with the test features that turn the
/// re-exported items on.
const NON_CATALOG_SCRIPT_CRATES: &[(&str, &[&str])] = &[("acacia-test", &["native"])];

/// Return the C# assembly (`Acacia.Engine`, `Acacia.Editor`, or
/// `Acacia.Testing`) that `package`'s `pub mod script` items twin against.
pub fn target_assembly_for_crate(package: &str) -> &'static str {
    for &(name, assembly) in TARGET_ASSEMBLY_MAP {
        if name == package {
            return assembly;
        }
    }
    if package.ends_with("-editor") {
        return "Acacia.Editor";
    }
    "Acacia.Engine"
}

/// Derive the portable Cargo feature set for every crate reachable from the
/// game composition roots (`acacia-runtime` and `acacia`) with every catalog
/// package turned on, and from the test-only script crates with their
/// features.
pub fn derive_crate_features(root: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let workspace = CargoWorkspace::read(root).map_err(|error| format!("read cargo workspace: {error}"))?;

    let mut runtime_features: BTreeSet<String> = generated_cargo_features_for_context(CargoFeatureContext::Runtime)
        .into_iter()
        .map(|feature| feature.name)
        .collect();
    runtime_features.extend(RUNTIME_CAPABILITY_FEATURES.iter().map(|&f| f.to_owned()));
    let runtime_selection = FeatureSelection {
        default_features: false,
        all_features: false,
        features: runtime_features.into_iter().collect(),
    };
    let runtime_crates = workspace
        .compiled_crates(&["acacia-runtime"], &runtime_selection, false)
        .map_err(|error| format!("resolve acacia-runtime catalog features: {error}"))?;

    let mut facade_features: BTreeSet<String> = generated_cargo_features_for_context(CargoFeatureContext::Facade)
        .into_iter()
        .map(|feature| feature.name)
        .collect();
    facade_features.extend(FACADE_CAPABILITY_FEATURES.iter().map(|&f| f.to_owned()));
    let facade_selection = FeatureSelection {
        default_features: false,
        all_features: false,
        features: facade_features.into_iter().collect(),
    };
    let facade_crates = workspace
        .compiled_crates(&["acacia"], &facade_selection, false)
        .map_err(|error| format!("resolve acacia facade catalog features: {error}"))?;

    let mut resolved = vec![runtime_crates, facade_crates];
    for &(crate_name, features) in NON_CATALOG_SCRIPT_CRATES {
        let selection = FeatureSelection {
            default_features: false,
            all_features: false,
            features: features.iter().map(|&feature| feature.to_owned()).collect(),
        };
        let crates = workspace
            .compiled_crates(&[crate_name], &selection, false)
            .map_err(|error| format!("resolve {crate_name} features: {error}"))?;
        resolved.push(crates);
    }
    Ok(merge_resolved_features(resolved))
}

/// Merge resolved per-crate feature maps while omitting `default` and
/// host-only OS/audio backend features.
pub fn merge_resolved_features(
    maps: impl IntoIterator<Item = BTreeMap<String, BTreeSet<String>>>,
) -> BTreeMap<String, Vec<String>> {
    let mut combined: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for map in maps {
        for (crate_name, features) in map {
            let slot = combined.entry(crate_name).or_default();
            for feature in features {
                if feature != "default" && !is_host_only_feature(&feature) {
                    slot.insert(feature);
                }
            }
        }
    }
    combined
        .into_iter()
        .map(|(crate_name, features)| (crate_name, features.into_iter().collect()))
        .collect()
}

/// Returns true when `feature` selects a host-only OS or audio backend that
/// should be omitted from portable `cargo-public-api` builds.
pub fn is_host_only_feature(feature: &str) -> bool {
    HOST_ONLY_FEATURES.contains(&feature)
}

/// Format the derived comma-separated feature list to pass to
/// `cargo-public-api` for `package`, or an empty string if none apply.
pub fn features_for_crate(derived: &BTreeMap<String, Vec<String>>, package: &str) -> String {
    derived
        .get(package)
        .map(|features| features.join(","))
        .unwrap_or_default()
}
