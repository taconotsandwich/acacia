use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistry, AssetRegistryError};

use crate::error::PkgError;

/// Merge a package's asset registry using canonical `pkg://` identities.
pub fn merge_package_assets(
    project_registry: &mut AssetRegistry,
    package_name: &str,
    package_registry: &AssetRegistry,
) -> Result<(), AssetRegistryError> {
    for entry in package_registry.all_entries() {
        let package_path = entry.path().strip_prefix("assets/").ok_or_else(|| {
            AssetRegistryError::InvalidAssetKey(format!(
                "package source asset path '{}' is not canonical",
                entry.path()
            ))
        })?;
        let key = AssetKey::package(package_name, package_path)
            .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))?;
        if project_registry.lookup_by_key(&key).is_none() {
            let canonical_path = key.to_string();
            project_registry.register_package_asset(&canonical_path, key, entry.type_name())?;
        }
    }
    Ok(())
}

/// Load a package's asset registry from its checkout directory.
/// Returns an empty registry if no `assets.registry` file exists.
pub fn load_package_registry(package_dir: &Path) -> Result<AssetRegistry, PkgError> {
    let registry_path = package_dir.join("assets.registry");
    if !registry_path.exists() {
        return Ok(AssetRegistry::new());
    }
    let content = std::fs::read_to_string(&registry_path)?;
    if content.trim().is_empty() {
        return Ok(AssetRegistry::new());
    }
    AssetRegistry::from_toml(&content).map_err(|e| PkgError::ManifestParseError {
        path: registry_path,
        reason: e.to_string(),
    })
}

/// A violation found during cross-boundary asset reference validation.
#[derive(Debug, Clone)]
pub struct CrossBoundaryViolation {
    /// The node name where the violation was found.
    pub node_name: String,
    /// The asset reference string that violates the boundary.
    pub reference: String,
    /// Explanation of why the reference is invalid.
    pub reason: String,
}

impl std::fmt::Display for CrossBoundaryViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "node '{}': reference '{}' -- {}",
            self.node_name, self.reference, self.reason
        )
    }
}

/// Validate that asset references in a package's node files use the correct
/// package identity. Only canonical `pkg://` and `builtin://` keys cross a
/// package boundary.
pub fn validate_cross_boundary_refs(
    package_name: &str,
    refs: &[(String, String)], // (node_name, reference_string)
) -> Vec<CrossBoundaryViolation> {
    let mut violations = Vec::new();
    for (node_name, reference) in refs {
        // Skip empty references
        if reference.is_empty() {
            continue;
        }
        if let Ok(key) = AssetKey::parse(reference) {
            if matches!(key.scheme(), "pkg" | "builtin") {
                continue;
            }
        }
        violations.push(CrossBoundaryViolation {
            node_name: node_name.clone(),
            reference: reference.clone(),
            reason: format!(
                "non-canonical asset reference in package '{package_name}'; \
                 expected a pkg:// or builtin:// key"
            ),
        });
    }

    violations
}

/// Extract all string values from an Acacia value table that look like asset references.
/// Returns `(node_name, reference)` pairs.
pub fn extract_asset_refs_from_node(
    node_name: &str,
    components: &acacia_binary::Table,
) -> Vec<(String, String)> {
    let mut refs = Vec::new();
    collect_string_refs(
        node_name,
        &acacia_binary::Value::Table(components.clone()),
        &mut refs,
    );
    refs
}

fn collect_string_refs(
    node_name: &str,
    value: &acacia_binary::Value,
    out: &mut Vec<(String, String)>,
) {
    match value {
        // Heuristic: references contain a path or a canonical URI scheme.
        acacia_binary::Value::String(s)
            if s.contains('/')
                || s.starts_with("project://")
                || s.starts_with("pkg://")
                || s.starts_with("builtin://") =>
        {
            out.push((node_name.to_string(), s.clone()));
        }
        acacia_binary::Value::String(_) => {}
        acacia_binary::Value::Table(table) => {
            for v in table.values() {
                collect_string_refs(node_name, v, out);
            }
        }
        acacia_binary::Value::Array(arr) => {
            for v in arr {
                collect_string_refs(node_name, v, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "tests/asset_merge/mod.rs"]
mod tests;
