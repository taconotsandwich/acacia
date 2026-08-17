use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(super) struct CargoDependencyInfo {
    pub(super) optional: bool,
    pub(super) default_features: bool,
    pub(super) path: Option<PathBuf>,
    /// Features the consumer enables on this dependency edge (the
    /// `features = [...]` array). Unioned across `[target.*]` variants of the
    /// same entry, matching cargo's per-crate feature unification.
    pub(super) features: Vec<String>,
}

#[derive(Debug)]
pub(super) struct CargoManifestInfo {
    pub(super) features: BTreeMap<String, Vec<String>>,
    pub(super) dependencies: BTreeMap<String, CargoDependencyInfo>,
    pub(super) build_dependencies: BTreeMap<String, CargoDependencyInfo>,
}

pub(super) fn read_cargo_manifest_info(path: &Path) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    Ok(CargoManifestInfo {
        features: read_cargo_features_from_text(path, &text)?,
        dependencies: read_cargo_dependencies(path, &manifest)?,
        build_dependencies: read_cargo_build_dependencies(path, &manifest)?,
    })
}

pub(super) fn read_cargo_manifest_info_optional_features(
    path: &Path,
) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = if manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some()
    {
        read_cargo_features_from_text(path, &text)?
    } else {
        BTreeMap::new()
    };
    Ok(CargoManifestInfo {
        features,
        dependencies: read_cargo_dependencies(path, &manifest)?,
        build_dependencies: read_cargo_build_dependencies(path, &manifest)?,
    })
}

pub(super) fn read_cargo_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    read_cargo_dependency_table(path, manifest, "dependencies")
}

/// Optional build-dependencies participate in `[features]` exactly like
/// optional regular dependencies (`dep:acacia-shader-aot` toggles the
/// shader-library bake in editor-runtime and editor-shell build scripts), so
/// the feature-entry contract needs them in the manifest model. They stay in
/// their own map: build edges never link into the produced artifact, so the
/// dependency-attribution walks must not see them.
pub(super) fn read_cargo_build_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    read_cargo_dependency_table(path, manifest, "build-dependencies")
}

fn read_cargo_dependency_table(
    path: &Path,
    manifest: &toml::Value,
    table_name: &str,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    let mut dependencies = BTreeMap::new();
    if let Some(table) = manifest.get(table_name).and_then(toml::Value::as_table) {
        merge_cargo_dependencies(path, table, &mut dependencies)?;
    }
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            if let Some(table) = target.get(table_name).and_then(toml::Value::as_table) {
                merge_cargo_dependencies(path, table, &mut dependencies)?;
            }
        }
    }
    Ok(dependencies)
}

fn merge_cargo_dependencies(
    manifest_path: &Path,
    table: &toml::map::Map<String, toml::Value>,
    dependencies: &mut BTreeMap<String, CargoDependencyInfo>,
) -> Result<(), String> {
    for (name, value) in table {
        let info = match value {
            toml::Value::String(_) => CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
            toml::Value::Table(table) => CargoDependencyInfo {
                optional: table
                    .get("optional")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false),
                default_features: table
                    .get("default-features")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true),
                path: table
                    .get("path")
                    .and_then(toml::Value::as_str)
                    .map(|value| {
                        manifest_path
                            .parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(value)
                            .join("Cargo.toml")
                    }),
                features: table
                    .get("features")
                    .and_then(toml::Value::as_array)
                    .map(|entries| {
                        entries
                            .iter()
                            .filter_map(toml::Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            other => {
                return Err(format!(
                    "dependency {name} in {} has unsupported TOML value {other:?}",
                    manifest_path.display()
                ))
            }
        };
        if let Some(existing) = dependencies.get_mut(name) {
            existing.optional &= info.optional;
            existing.default_features |= info.default_features;
            if let (Some(existing_path), Some(dependency_path)) = (&existing.path, &info.path) {
                if existing_path != dependency_path {
                    return Err(format!(
                        "dependency {name} in {} uses multiple local paths: {} and {}",
                        manifest_path.display(),
                        existing_path.display(),
                        dependency_path.display()
                    ));
                }
            }
            if existing.path.is_none() {
                existing.path = info.path;
            }
            for feature in info.features {
                if !existing.features.contains(&feature) {
                    existing.features.push(feature);
                }
            }
        } else {
            dependencies.insert(name.clone(), info);
        }
    }
    Ok(())
}

pub(super) fn read_target_feature_names(
    target_manifest: &Path,
    cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<BTreeSet<String>, String> {
    let target_manifest = target_manifest
        .canonicalize()
        .unwrap_or_else(|_| target_manifest.to_path_buf());
    if let Some(features) = cache.get(&target_manifest) {
        return Ok(features.clone());
    }
    let text = std::fs::read_to_string(&target_manifest)
        .map_err(|err| format!("read {}: {err}", target_manifest.display()))?;
    let features = read_cargo_features_from_text(&target_manifest, &text)?
        .into_keys()
        .collect::<BTreeSet<_>>();
    cache.insert(target_manifest, features.clone());
    Ok(features)
}

pub(super) fn read_cargo_features_from_text(
    path: &Path,
    text: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{} has no [features] table", path.display()))?;
    let mut parsed = BTreeMap::new();
    for (name, entries) in features {
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("feature {name} in {} is not an array", path.display()))?
            .iter()
            .map(|entry| {
                entry.as_str().map(str::to_string).ok_or_else(|| {
                    format!(
                        "feature {name} in {} has a non-string entry",
                        path.display()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        parsed.insert(name.clone(), entries);
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_specific_dependencies_are_part_of_the_manifest_model() {
        let manifest = r#"
[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
acacia-net = { path = "../acacia-net", default-features = false, optional = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
acacia-net = { path = "../acacia-net", default-features = false, optional = true }
"#
        .parse::<toml::Value>()
        .unwrap();
        let dependencies =
            read_cargo_dependencies(Path::new("crates/acacia-runtime/Cargo.toml"), &manifest)
                .unwrap();
        let net = dependencies.get("acacia-net").unwrap();

        assert!(net.optional);
        assert!(!net.default_features);
        assert_eq!(
            net.path.as_deref(),
            Some(Path::new("crates/acacia-runtime/../acacia-net/Cargo.toml"))
        );
    }

    #[test]
    fn optional_build_dependencies_are_declared_but_stay_out_of_the_target_graph() {
        // Mirrors how acacia-editor-shell gates its optional pack-time shader
        // tool: an optional [build-dependencies] entry (and a target-scoped
        // one) must be visible to the feature-entry declaration check, yet
        // must never enter the target dependency graph the ownership contracts
        // police.
        let manifest = r#"
[build-dependencies]
acacia-shader-aot = { path = "../acacia-shader-aot", optional = true }

[target.'cfg(unix)'.build-dependencies]
acacia-host-tool = { path = "../acacia-host-tool", optional = true }
"#
        .parse::<toml::Value>()
        .unwrap();
        let path = Path::new("crates/acacia-editor-shell/Cargo.toml");

        let build_dependencies = read_cargo_build_dependencies(path, &manifest).unwrap();
        let aot = build_dependencies.get("acacia-shader-aot").unwrap();
        assert!(aot.optional);
        assert_eq!(
            aot.path.as_deref(),
            Some(Path::new(
                "crates/acacia-editor-shell/../acacia-shader-aot/Cargo.toml"
            ))
        );
        assert!(
            build_dependencies.contains_key("acacia-host-tool"),
            "target-scoped [target.*.build-dependencies] must be read too"
        );

        // The build-tool table must not leak into the target graph.
        assert!(
            read_cargo_dependencies(path, &manifest).unwrap().is_empty(),
            "build-dependencies must not appear in the target dependency graph"
        );

        // The lookup a `dep:` feature entry resolves through sees the optional
        // build tool, while the runtime dependency map does not.
        let info = CargoManifestInfo {
            features: BTreeMap::new(),
            dependencies: read_cargo_dependencies(path, &manifest).unwrap(),
            build_dependencies,
        };
        assert!(info
            .dependencies
            .get("acacia-shader-aot")
            .or_else(|| info.build_dependencies.get("acacia-shader-aot"))
            .is_some());
        assert!(!info.dependencies.contains_key("acacia-shader-aot"));
    }

    #[test]
    fn dependency_edge_features_are_read_and_unioned_across_target_tables() {
        // Inline `features = [...]`, the string short form and a plain path dep
        // (no edge features), and the acacia-runtime shape where one optional
        // dependency carries different features in two target tables — cargo
        // unifies those, so the manifest model must union them.
        let manifest = r#"
[dependencies]
acacia-loader = { path = "../acacia-loader", features = ["lz4", "zstd"] }
acacia-core = { path = "../acacia-core" }
serde = "1"

[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
acacia-net = { path = "../acacia-net", features = ["ffi-quic"], optional = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
acacia-net = { path = "../acacia-net", features = ["ffi"], optional = true }
"#
        .parse::<toml::Value>()
        .unwrap();
        let dependencies =
            read_cargo_dependencies(Path::new("crates/acacia/Cargo.toml"), &manifest).unwrap();

        assert_eq!(
            dependencies.get("acacia-loader").unwrap().features,
            vec!["lz4".to_string(), "zstd".to_string()]
        );
        assert!(dependencies.get("acacia-core").unwrap().features.is_empty());
        assert!(dependencies.get("serde").unwrap().features.is_empty());

        let net_features = dependencies
            .get("acacia-net")
            .unwrap()
            .features
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>();
        assert_eq!(
            net_features,
            BTreeSet::from(["ffi".to_string(), "ffi-quic".to_string()]),
            "features must union across target dependency tables"
        );
    }
}
