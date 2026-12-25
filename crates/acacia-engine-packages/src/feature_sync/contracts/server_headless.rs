use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

use crate::{
    cargo_workspace::{CargoWorkspace, CargoWorkspaceError, Enabled, FeatureSelection},
    catalog, package_spec,
};

use super::{crate_ownership_map, package_dependency_closure};
use crate::feature_sync::{EnginePackageContextReport, FeatureSyncError};

/// The crate a dedicated server's features are features of.
const RUNTIME: &str = "acacia-runtime";

/// The feature a client crate has for its data alone: all a server that
/// simulates that data links of the crate.
const DATA_FEATURE: &str = "asset-data";

#[derive(Clone, Debug, Default)]
struct ResolvedFeatureInventory {
    packages: BTreeSet<String>,
    features: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
    resolve: Option<CargoResolve>,
}

#[derive(Deserialize)]
struct CargoPackage {
    id: String,
    name: String,
    manifest_path: PathBuf,
}

#[derive(Deserialize)]
struct CargoResolve {
    nodes: Vec<CargoNode>,
}

#[derive(Deserialize)]
struct CargoNode {
    id: String,
    features: Vec<String>,
    deps: Vec<CargoNodeDependency>,
}

#[derive(Deserialize)]
struct CargoNodeDependency {
    pkg: String,
    dep_kinds: Vec<CargoDependencyKind>,
}

#[derive(Deserialize)]
struct CargoDependencyKind {
    kind: Option<String>,
}

pub(crate) fn managed_server_headlessness_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, FeatureSyncError> {
    let owners = crate_ownership_map();
    let scripting_features = server_features_for_package("acacia-script-cs");
    let mut cache = BTreeMap::<Vec<String>, ResolvedFeatureInventory>::new();
    let scripting_inventory = resolved_runtime_inventory_cached(root, &scripting_features, &mut cache)?;
    let mut mismatches = client_only_mismatches(&CargoWorkspace::read(root)?, &owners)?;

    for spec in catalog().iter().filter(|spec| !spec.server_runtime_features.is_empty()) {
        let package_features = server_features_for_package(spec.id);
        let package_inventory = resolved_runtime_inventory_cached(root, &package_features, &mut cache)?;
        let combined_features = package_features
            .union(&scripting_features)
            .cloned()
            .collect::<BTreeSet<_>>();
        let combined_inventory = resolved_runtime_inventory_cached(root, &combined_features, &mut cache)?;

        collect_managed_server_interaction_mismatches(
            spec.id,
            &package_inventory,
            &scripting_inventory,
            &combined_inventory,
            &owners,
            &mut mismatches,
        );
    }

    Ok(EnginePackageContextReport {
        name: "managed-server-headlessness",
        manifest: root.join("crates/acacia-runtime/Cargo.toml"),
        mismatches: mismatches.into_iter().collect(),
    })
}

/// What a dedicated server turns on that only a client has: a client feature
/// of the runtime, or a crate that only packages without a server feature own,
/// beyond that crate's [`DATA_FEATURE`]. The server features of each package
/// resolve on their own, so that no package hides behind another, and then all
/// together, for the weak forwards that apply only where two packages meet.
/// Each part is reported where it comes in, with the path of features that
/// leads to it, and not again for what it turns on.
fn client_only_mismatches(
    workspace: &CargoWorkspace,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
) -> Result<BTreeSet<String>, CargoWorkspaceError> {
    let server_features = catalog()
        .iter()
        .flat_map(|spec| spec.server_runtime_features)
        .collect::<BTreeSet<_>>();
    let client_features = catalog()
        .iter()
        .flat_map(|spec| spec.runtime_features)
        .filter(|feature| !server_features.contains(feature))
        .copied()
        .collect::<BTreeSet<_>>();
    let mut selections = catalog()
        .iter()
        .filter(|spec| !spec.server_runtime_features.is_empty())
        .map(|spec| server_features_for_package(spec.id))
        .collect::<Vec<_>>();
    selections.push(selections.iter().flatten().cloned().collect());

    let mut mismatches = BTreeMap::new();
    for features in selections {
        let selection = FeatureSelection {
            default_features: false,
            all_features: false,
            features: features.into_iter().collect(),
        };
        let server = workspace.linked_by(&[RUNTIME], &selection)?;
        let client_only = server
            .parts()
            .filter(|part| match part.feature.as_deref() {
                Some(feature) if part.crate_name == RUNTIME => client_features.contains(feature),
                feature => {
                    owners
                        .get(part.crate_name.as_str())
                        .is_some_and(|owning_packages| !has_server_owner(owning_packages))
                        && match feature {
                            Some(feature) => feature != DATA_FEATURE,
                            None => !server.has_feature(&part.crate_name, DATA_FEATURE),
                        }
                }
            })
            .collect::<BTreeSet<_>>();
        for &part in &client_only {
            let path = server.path(part);
            let whole_crate = Enabled {
                feature: None,
                ..part.clone()
            };
            let comes_with_another = path[..path.len() - 1].iter().any(|cause| client_only.contains(cause))
                || part.feature.is_some() && client_only.contains(&whole_crate);
            if comes_with_another {
                continue;
            }
            mismatches
                .entry((path[0].clone(), part.clone()))
                .or_insert_with(|| client_only_mismatch(&path));
        }
    }
    Ok(mismatches.into_values().collect())
}

/// `path` leads from what the server is built with to what only a client has.
fn client_only_mismatch(path: &[&Enabled]) -> String {
    let server = catalog()
        .iter()
        .find(|spec| {
            path[0]
                .feature
                .as_deref()
                .is_some_and(|feature| spec.server_runtime_features.contains(&feature))
        })
        .map_or_else(
            || "a dedicated server".to_owned(),
            |spec| format!("dedicated-server package {}", spec.id),
        );
    let steps = path.iter().map(ToString::to_string).collect::<Vec<_>>();
    format!(
        "{server} turns on {}, which only a client has: {}; a server links at most the `{DATA_FEATURE}` feature of a \
         client crate, and forwards to a dependency that a client feature is named after as `dependency?/feature`",
        steps[steps.len() - 1],
        steps.join(" -> ")
    )
}

/// Whether one of the packages runs in a dedicated server.
fn has_server_owner(owning_packages: &[&str]) -> bool {
    owning_packages
        .iter()
        .any(|owner| package_spec(owner).is_some_and(|spec| !spec.server_runtime_features.is_empty()))
}

fn server_features_for_package(package_id: &str) -> BTreeSet<String> {
    let mut package_ids = package_dependency_closure(package_id);
    if let Some(spec) = package_spec(package_id) {
        package_ids.insert(spec.id);
    }

    let mut features = BTreeSet::from(["server".to_string()]);
    for package_id in package_ids {
        if let Some(spec) = package_spec(package_id) {
            features.extend(
                spec.server_runtime_features
                    .iter()
                    .map(|feature| (*feature).to_string()),
            );
        }
    }
    features
}

fn resolved_runtime_inventory_cached(
    root: &Path,
    features: &BTreeSet<String>,
    cache: &mut BTreeMap<Vec<String>, ResolvedFeatureInventory>,
) -> Result<ResolvedFeatureInventory, FeatureSyncError> {
    let key = features.iter().cloned().collect::<Vec<_>>();
    if let Some(inventory) = cache.get(&key) {
        return Ok(inventory.clone());
    }

    let inventory = resolved_runtime_inventory(root, &key)?;
    cache.insert(key, inventory.clone());
    Ok(inventory)
}

fn resolved_runtime_inventory(root: &Path, features: &[String]) -> Result<ResolvedFeatureInventory, FeatureSyncError> {
    let runtime_manifest = root.join("crates/acacia-runtime/Cargo.toml");
    let qualified_features = features
        .iter()
        .map(|feature| format!("acacia-runtime/{feature}"))
        .collect::<Vec<_>>()
        .join(",");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = Command::new(cargo)
        .current_dir(root)
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(&runtime_manifest)
        .arg("--no-default-features")
        .arg("--locked")
        .arg("--features")
        .arg(qualified_features)
        .output()
        .map_err(|source| FeatureSyncError::CargoMetadataSpawn { source })?;
    if !output.status.success() {
        return Err(FeatureSyncError::CargoMetadataNonZeroExit {
            features: features.to_vec(),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }

    let metadata = serde_json::from_slice::<CargoMetadata>(&output.stdout)
        .map_err(|source| FeatureSyncError::CargoMetadataParse { source })?;
    resolved_normal_inventory(&runtime_manifest, metadata)
}

fn resolved_normal_inventory(
    runtime_manifest: &Path,
    metadata: CargoMetadata,
) -> Result<ResolvedFeatureInventory, FeatureSyncError> {
    let expected_manifest = runtime_manifest
        .canonicalize()
        .unwrap_or_else(|_| runtime_manifest.to_path_buf());
    let root_id = metadata
        .packages
        .iter()
        .find(|package| {
            package.name == "acacia-runtime"
                && package
                    .manifest_path
                    .canonicalize()
                    .unwrap_or_else(|_| package.manifest_path.clone())
                    == expected_manifest
        })
        .map(|package| package.id.clone())
        .ok_or(FeatureSyncError::CargoMetadataMissingRuntime)?;
    let resolve = metadata.resolve.ok_or(FeatureSyncError::CargoMetadataMissingResolve)?;
    let packages = metadata
        .packages
        .into_iter()
        .map(|package| (package.id, package.name))
        .collect::<BTreeMap<_, _>>();
    let nodes = resolve
        .nodes
        .into_iter()
        .map(|node| (node.id.clone(), node))
        .collect::<BTreeMap<_, _>>();
    let mut inventory = ResolvedFeatureInventory::default();
    let mut visited = BTreeSet::new();
    let mut pending = VecDeque::from([root_id]);

    while let Some(package_id) = pending.pop_front() {
        if !visited.insert(package_id.clone()) {
            continue;
        }
        let package_name = packages
            .get(&package_id)
            .ok_or_else(|| FeatureSyncError::CargoMetadataMissingPackage { id: package_id.clone() })?;
        let node = nodes
            .get(&package_id)
            .ok_or_else(|| FeatureSyncError::CargoMetadataMissingNode { id: package_id.clone() })?;
        inventory.packages.insert(package_name.clone());
        inventory
            .features
            .entry(package_name.clone())
            .or_default()
            .extend(node.features.iter().cloned());
        for dependency in &node.deps {
            if dependency
                .dep_kinds
                .iter()
                .any(|dependency_kind| dependency_kind.kind.is_none())
            {
                pending.push_back(dependency.pkg.clone());
            }
        }
    }

    Ok(inventory)
}

fn collect_managed_server_interaction_mismatches(
    package_id: &str,
    package_inventory: &ResolvedFeatureInventory,
    scripting_inventory: &ResolvedFeatureInventory,
    combined_inventory: &ResolvedFeatureInventory,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
    mismatches: &mut BTreeSet<String>,
) {
    for (&crate_name, owning_packages) in owners {
        if has_server_owner(owning_packages) {
            continue;
        }
        if !combined_inventory.packages.contains(crate_name) {
            continue;
        }

        let present_individually =
            package_inventory.packages.contains(crate_name) || scripting_inventory.packages.contains(crate_name);
        if !present_individually {
            mismatches.insert(format!(
                "managed dedicated-server package {package_id} activates crate {crate_name} (owned by {}) only when combined with acacia-script-cs; its owners expose no server runtime feature",
                owning_packages.join(", ")
            ));
            continue;
        }

        let empty = BTreeSet::new();
        let package_features = package_inventory.features.get(crate_name).unwrap_or(&empty);
        let scripting_features = scripting_inventory.features.get(crate_name).unwrap_or(&empty);
        if let Some(combined_features) = combined_inventory.features.get(crate_name) {
            for feature in combined_features
                .iter()
                .filter(|feature| !package_features.contains(*feature) && !scripting_features.contains(*feature))
            {
                mismatches.insert(format!(
                    "managed dedicated-server package {package_id} enables {crate_name}/{feature} (owned by {}) only when combined with acacia-script-cs; its owners expose no server runtime feature",
                    owning_packages.join(", ")
                ));
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/feature_sync/contracts/server_headless/mod.rs"]
mod tests;
