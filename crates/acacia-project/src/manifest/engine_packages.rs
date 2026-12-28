//! The `[engine.packages]` table as the Packages routes read and write it.

use std::path::Path;

use acacia_engine_packages::{EnginePackageDomain, EnginePackageKind, ResolvedEnginePackages, catalog};
use serde_json::{Value, json};

/// `manifest_bytes` with the requested optional engine packages as the
/// `enabled` list of `[engine.packages]`, the rest of the file as it was.
/// `project_root` names the file in an error.
pub fn engine_packages_manifest_bytes(
    project_root: &Path,
    manifest_bytes: &[u8],
    requested: &[String],
) -> Result<Vec<u8>, String> {
    let manifest_path =
        super::find_project_manifest(project_root).unwrap_or_else(|_| project_root.join("project.acaprj"));
    let text = std::str::from_utf8(manifest_bytes)
        .map_err(|err| format!("failed to decode {}: {err}", manifest_path.display()))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("failed to parse {}: {err}", manifest_path.display()))?;
    let mut enabled = toml_edit::Array::default();
    for package in requested {
        enabled.push(package.as_str());
    }
    enabled.set_trailing_comma(false);
    document["engine"]["packages"]["enabled"] = toml_edit::value(enabled);
    Ok(document.to_string().into_bytes())
}

/// The engine package catalog with a project's selection, as the engine
/// packages list route answers it.
pub fn engine_packages_value(packages: &ResolvedEnginePackages) -> Value {
    let package_values = catalog()
        .iter()
        .filter(|package| package.domain != EnginePackageDomain::Editor)
        .map(|package| {
            json!({
                "id": package.id,
                "displayName": package.display_name,
                "description": package.description,
                "required": package.kind == EnginePackageKind::Required,
                "requested": packages.requested().iter().any(|id| id == package.id),
                "enabled": packages.contains(package.id),
                "requires": package.requires,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "requested": packages.requested(),
        "enabled": packages.enabled(),
        "packages": package_values,
    })
}
