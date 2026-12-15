use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use crate::cargo_workspace::CargoWorkspaceError;

#[derive(Debug)]
pub(crate) struct CargoDependencyInfo {
    pub(crate) optional: bool,
    pub(crate) default_features: bool,
    pub(crate) path: Option<PathBuf>,
    /// Features the consumer enables on this dependency edge (the
    /// `features = [...]` array). Unioned across `[target.*]` variants of the
    /// same entry, matching cargo's per-crate feature unification.
    pub(crate) features: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct CargoManifestInfo {
    pub(crate) features: BTreeMap<String, Vec<String>>,
    pub(crate) dependencies: BTreeMap<String, CargoDependencyInfo>,
    pub(crate) build_dependencies: BTreeMap<String, CargoDependencyInfo>,
    pub(crate) dev_dependencies: BTreeMap<String, CargoDependencyInfo>,
}

pub(crate) fn read_cargo_manifest_info(path: &Path) -> Result<CargoManifestInfo, CargoWorkspaceError> {
    let text = std::fs::read_to_string(path).map_err(|source| CargoWorkspaceError::ReadManifest {
        path: path.to_path_buf(),
        source,
    })?;
    let manifest = toml::from_str::<toml::Value>(&text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(CargoManifestInfo {
        features: read_cargo_features_from_text(path, &text)?,
        dependencies: read_cargo_dependencies(path, &manifest)?,
        build_dependencies: read_cargo_build_dependencies(path, &manifest)?,
        dev_dependencies: read_cargo_dev_dependencies(path, &manifest)?,
    })
}

pub(crate) fn read_cargo_manifest_info_optional_features(
    path: &Path,
) -> Result<CargoManifestInfo, CargoWorkspaceError> {
    let text = std::fs::read_to_string(path).map_err(|source| CargoWorkspaceError::ReadManifest {
        path: path.to_path_buf(),
        source,
    })?;
    read_cargo_manifest_info_from_text(path, &text)
}

/// The model of `text`, the manifest at `path`, which may have no
/// `[features]`.
pub(crate) fn read_cargo_manifest_info_from_text(
    path: &Path,
    text: &str,
) -> Result<CargoManifestInfo, CargoWorkspaceError> {
    let manifest = toml::from_str::<toml::Value>(text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: path.to_path_buf(),
        source,
    })?;
    let features = if manifest.get("features").and_then(toml::Value::as_table).is_some() {
        read_cargo_features_from_text(path, text)?
    } else {
        BTreeMap::new()
    };
    Ok(CargoManifestInfo {
        features,
        dependencies: read_cargo_dependencies(path, &manifest)?,
        build_dependencies: read_cargo_build_dependencies(path, &manifest)?,
        dev_dependencies: read_cargo_dev_dependencies(path, &manifest)?,
    })
}

/// The `[package]` name of the manifest at `path`.
pub(crate) fn read_cargo_package_name(path: &Path, text: &str) -> Result<String, CargoWorkspaceError> {
    let manifest = toml::from_str::<toml::Value>(text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: path.to_path_buf(),
        source,
    })?;
    manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| CargoWorkspaceError::MissingPackageName {
            path: path.to_path_buf(),
        })
}

/// The member folders the root manifest at `path` lists. Members are listed
/// one by one, and `[workspace.dependencies]` gives them no local paths: the
/// manifest model follows only a member's own `path` edges.
pub(crate) fn read_cargo_workspace_members(path: &Path, text: &str) -> Result<Vec<String>, CargoWorkspaceError> {
    let manifest = toml::from_str::<toml::Value>(text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: path.to_path_buf(),
        source,
    })?;
    let workspace = manifest
        .get("workspace")
        .ok_or_else(|| CargoWorkspaceError::MissingWorkspaceTable {
            path: path.to_path_buf(),
        })?;
    if let Some(inherited) = workspace
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .and_then(|table| table.iter().find(|(_, value)| value.get("path").is_some()))
    {
        return Err(CargoWorkspaceError::WorkspaceDependencyPath {
            dependency: inherited.0.clone(),
            path: path.to_path_buf(),
        });
    }
    workspace
        .get("members")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| CargoWorkspaceError::MissingWorkspaceMembers {
            path: path.to_path_buf(),
        })?
        .iter()
        .map(|member| match member.as_str() {
            Some(member) if !member.contains(['*', '?', '[']) => Ok(member.to_owned()),
            _ => Err(CargoWorkspaceError::InvalidWorkspaceMember {
                member: format!("{member:?}"),
                path: path.to_path_buf(),
            }),
        })
        .collect()
}

pub(crate) fn read_cargo_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, CargoWorkspaceError> {
    read_cargo_dependency_table(path, manifest, "dependencies")
}

/// Optional build-dependencies participate in `[features]` exactly like
/// optional regular dependencies (`dep:acacia-shader-aot` toggles the
/// shader-library bake in editor-runtime and editor-app build scripts), so
/// the feature-entry contract needs them in the manifest model. They stay in
/// their own map: build edges never link into the produced artifact, so the
/// dependency-attribution walks must not see them.
pub(crate) fn read_cargo_build_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, CargoWorkspaceError> {
    read_cargo_dependency_table(path, manifest, "build-dependencies")
}

/// Development dependencies build only with a crate's own tests, benches and
/// examples, so they stay in their own map too.
pub(crate) fn read_cargo_dev_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, CargoWorkspaceError> {
    read_cargo_dependency_table(path, manifest, "dev-dependencies")
}

fn read_cargo_dependency_table(
    path: &Path,
    manifest: &toml::Value,
    table_name: &str,
) -> Result<BTreeMap<String, CargoDependencyInfo>, CargoWorkspaceError> {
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
) -> Result<(), CargoWorkspaceError> {
    for (name, value) in table {
        let info = match value {
            toml::Value::String(_) => CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
                features: Vec::new(),
            },
            toml::Value::Table(table) => CargoDependencyInfo {
                optional: table.get("optional").and_then(toml::Value::as_bool).unwrap_or(false),
                default_features: table
                    .get("default-features")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true),
                path: table.get("path").and_then(toml::Value::as_str).map(|value| {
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
                return Err(CargoWorkspaceError::UnsupportedDependencyValue {
                    dependency: name.clone(),
                    path: manifest_path.to_path_buf(),
                    value: format!("{other:?}"),
                });
            }
        };
        if let Some(existing) = dependencies.get_mut(name) {
            existing.optional &= info.optional;
            existing.default_features |= info.default_features;
            if let (Some(existing_path), Some(dependency_path)) = (&existing.path, &info.path)
                && existing_path != dependency_path
            {
                return Err(CargoWorkspaceError::ConflictingDependencyPaths {
                    dependency: name.clone(),
                    path: manifest_path.to_path_buf(),
                    first: existing_path.clone(),
                    second: dependency_path.clone(),
                });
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

pub(crate) fn read_target_feature_names(
    target_manifest: &Path,
    cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<BTreeSet<String>, CargoWorkspaceError> {
    let target_manifest = target_manifest
        .canonicalize()
        .unwrap_or_else(|_| target_manifest.to_path_buf());
    if let Some(features) = cache.get(&target_manifest) {
        return Ok(features.clone());
    }
    let text = std::fs::read_to_string(&target_manifest).map_err(|source| CargoWorkspaceError::ReadManifest {
        path: target_manifest.clone(),
        source,
    })?;
    let features = read_cargo_features_from_text(&target_manifest, &text)?
        .into_keys()
        .collect::<BTreeSet<_>>();
    cache.insert(target_manifest, features.clone());
    Ok(features)
}

pub(crate) fn read_cargo_features_from_text(
    path: &Path,
    text: &str,
) -> Result<BTreeMap<String, Vec<String>>, CargoWorkspaceError> {
    let manifest = toml::from_str::<toml::Value>(text).map_err(|source| CargoWorkspaceError::ParseManifest {
        path: path.to_path_buf(),
        source,
    })?;
    let features = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| CargoWorkspaceError::MissingFeaturesTable {
            path: path.to_path_buf(),
        })?;
    let mut parsed = BTreeMap::new();
    for (name, entries) in features {
        let entries = entries
            .as_array()
            .ok_or_else(|| CargoWorkspaceError::FeatureNotArray {
                feature: name.clone(),
                path: path.to_path_buf(),
            })?
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| CargoWorkspaceError::FeatureEntryNotString {
                        feature: name.clone(),
                        path: path.to_path_buf(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        parsed.insert(name.clone(), entries);
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "../tests/feature_sync/cargo_manifest/mod.rs"]
mod tests;
