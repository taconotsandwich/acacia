use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

use crate::{catalog, package_spec};

use super::{crate_ownership_map, package_dependency_closure};
use crate::feature_sync::EnginePackageContextReport;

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
) -> Result<EnginePackageContextReport, String> {
    let owners = crate_ownership_map();
    let scripting_features = server_features_for_package("acacia-script-cs");
    let mut cache = BTreeMap::<Vec<String>, ResolvedFeatureInventory>::new();
    let scripting_inventory =
        resolved_runtime_inventory_cached(root, &scripting_features, &mut cache)?;
    let mut mismatches = BTreeSet::new();

    for spec in catalog()
        .iter()
        .filter(|spec| !spec.server_runtime_features.is_empty())
    {
        let package_features = server_features_for_package(spec.id);
        let package_inventory =
            resolved_runtime_inventory_cached(root, &package_features, &mut cache)?;
        let combined_features = package_features
            .union(&scripting_features)
            .cloned()
            .collect::<BTreeSet<_>>();
        let combined_inventory =
            resolved_runtime_inventory_cached(root, &combined_features, &mut cache)?;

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
) -> Result<ResolvedFeatureInventory, String> {
    let key = features.iter().cloned().collect::<Vec<_>>();
    if let Some(inventory) = cache.get(&key) {
        return Ok(inventory.clone());
    }

    let inventory = resolved_runtime_inventory(root, &key)?;
    cache.insert(key, inventory.clone());
    Ok(inventory)
}

fn resolved_runtime_inventory(
    root: &Path,
    features: &[String],
) -> Result<ResolvedFeatureInventory, String> {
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
        .map_err(|error| format!("resolve managed server Cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "resolve managed server Cargo metadata for features [{}]: {}",
            features.join(","),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    let metadata = serde_json::from_slice::<CargoMetadata>(&output.stdout)
        .map_err(|error| format!("parse managed server Cargo metadata: {error}"))?;
    resolved_normal_inventory(&runtime_manifest, metadata)
}

fn resolved_normal_inventory(
    runtime_manifest: &Path,
    metadata: CargoMetadata,
) -> Result<ResolvedFeatureInventory, String> {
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
        .ok_or_else(|| "managed server Cargo metadata omitted acacia-runtime".to_string())?;
    let resolve = metadata
        .resolve
        .ok_or_else(|| "managed server Cargo metadata omitted its resolve graph".to_string())?;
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
            .ok_or_else(|| format!("managed server Cargo metadata omitted package {package_id}"))?;
        let node = nodes.get(&package_id).ok_or_else(|| {
            format!("managed server Cargo metadata omitted resolve node {package_id}")
        })?;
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
        if owning_packages.iter().any(|owner| {
            package_spec(owner).is_some_and(|spec| !spec.server_runtime_features.is_empty())
        }) {
            continue;
        }
        if !combined_inventory.packages.contains(crate_name) {
            continue;
        }

        let present_individually = package_inventory.packages.contains(crate_name)
            || scripting_inventory.packages.contains(crate_name);
        if !present_individually {
            mismatches.insert(format!(
                "managed dedicated-server package {package_id} activates crate {crate_name} (owned by {}) only when combined with acacia-script-cs; its owners expose no server runtime feature",
                owning_packages.join(", ")
            ));
            continue;
        }

        let empty = BTreeSet::new();
        let package_features = package_inventory.features.get(crate_name).unwrap_or(&empty);
        let scripting_features = scripting_inventory
            .features
            .get(crate_name)
            .unwrap_or(&empty);
        if let Some(combined_features) = combined_inventory.features.get(crate_name) {
            for feature in combined_features.iter().filter(|feature| {
                !package_features.contains(*feature) && !scripting_features.contains(*feature)
            }) {
                mismatches.insert(format!(
                    "managed dedicated-server package {package_id} enables {crate_name}/{feature} (owned by {}) only when combined with acacia-script-cs; its owners expose no server runtime feature",
                    owning_packages.join(", ")
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_delta_rejects_presentation_but_allows_server_owned_core() {
        let package_inventory = ResolvedFeatureInventory {
            packages: BTreeSet::from(["acacia-render2d".to_string()]),
            features: BTreeMap::from([(
                "acacia-render2d".to_string(),
                BTreeSet::from(["asset-data".to_string()]),
            )]),
        };
        let scripting_inventory = ResolvedFeatureInventory {
            packages: BTreeSet::from(["acacia-script-cs".to_string()]),
            features: BTreeMap::from([(
                "acacia-script-cs".to_string(),
                BTreeSet::from(["acacia-core".to_string()]),
            )]),
        };
        let combined_inventory = ResolvedFeatureInventory {
            packages: BTreeSet::from([
                "acacia-render".to_string(),
                "acacia-render2d".to_string(),
                "acacia-script-cs".to_string(),
            ]),
            features: BTreeMap::from([
                (
                    "acacia-render2d".to_string(),
                    BTreeSet::from(["asset-data".to_string(), "render".to_string()]),
                ),
                (
                    "acacia-script-cs".to_string(),
                    BTreeSet::from(["acacia-core".to_string(), "dimension-3d".to_string()]),
                ),
            ]),
        };
        let mut mismatches = BTreeSet::new();

        collect_managed_server_interaction_mismatches(
            "acacia-tilemap",
            &package_inventory,
            &scripting_inventory,
            &combined_inventory,
            &crate_ownership_map(),
            &mut mismatches,
        );

        assert_eq!(mismatches.len(), 2, "{mismatches:#?}");
        assert!(mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("activates crate acacia-render ") }));
        assert!(mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("enables acacia-render2d/render ") }));
        assert!(
            mismatches
                .iter()
                .all(|mismatch| !mismatch.contains("acacia-script-cs/dimension-3d")),
            "server-owned core dimension propagation is expected: {mismatches:#?}"
        );
    }
}
