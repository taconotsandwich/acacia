use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(super) struct CargoDependencyInfo {
    pub(super) optional: bool,
    pub(super) default_features: bool,
    pub(super) path: Option<PathBuf>,
}

#[derive(Debug)]
pub(super) struct CargoManifestInfo {
    pub(super) features: BTreeMap<String, Vec<String>>,
    pub(super) dependencies: BTreeMap<String, CargoDependencyInfo>,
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
    })
}

pub(super) fn read_cargo_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    let mut dependencies = BTreeMap::new();
    let Some(table) = manifest.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(dependencies);
    };
    for (name, value) in table {
        let info = match value {
            toml::Value::String(_) => CargoDependencyInfo {
                optional: false,
                default_features: true,
                path: None,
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
                        path.parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(value)
                            .join("Cargo.toml")
                    }),
            },
            other => {
                return Err(format!(
                    "dependency {name} in {} has unsupported TOML value {other:?}",
                    path.display()
                ))
            }
        };
        dependencies.insert(name.clone(), info);
    }
    Ok(dependencies)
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
