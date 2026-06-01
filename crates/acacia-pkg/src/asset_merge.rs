use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistry};

use crate::error::PkgError;

/// Merge a package's asset registry into the project registry, prefixing
/// paths with the package namespace (`{pkg_name}::{key}`).
pub fn merge_package_assets(
    project_registry: &mut AssetRegistry,
    package_name: &str,
    package_registry: &AssetRegistry,
) {
    for entry in package_registry.all_entries() {
        let namespaced_path = format!("{package_name}::{}", entry.path);
        let key = match AssetKey::package(package_name, &entry.path) {
            Ok(key) => key,
            Err(_) => continue,
        };
        // Only add if not already present (project entries take precedence)
        if project_registry.lookup_by_key(&key).is_none()
            && project_registry.lookup_by_path(&namespaced_path).is_none()
        {
            let id = key.deterministic_id();
            let _ = project_registry.register_with_id_and_key(id, &namespaced_path, key);
        }
    }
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
/// package namespace prefix. References from within a package should either:
/// - Use the `{pkg_name}::` prefix to refer to assets in the same package
/// - Use `{other_pkg}::` prefix to refer to assets in other packages
/// - Use `pkg://` or `builtin://` canonical asset URI schemes
/// - Use `assets://` scheme for legacy engine built-in assets
///
/// References that use bare paths (no namespace prefix) are violations because
/// they would resolve against the project's asset namespace, not the package's.
pub fn validate_cross_boundary_refs(
    package_name: &str,
    refs: &[(String, String)], // (node_name, reference_string)
) -> Vec<CrossBoundaryViolation> {
    let mut violations = Vec::new();
    let prefix = format!("{package_name}::");

    for (node_name, reference) in refs {
        // Skip empty references
        if reference.is_empty() {
            continue;
        }
        // Allow assets:// scheme (engine built-in)
        if reference.starts_with("assets://") {
            continue;
        }
        // Allow canonical package and built-in asset keys.
        if let Ok(key) = AssetKey::parse(reference) {
            if matches!(key.scheme(), "pkg" | "builtin") {
                continue;
            }
        }
        // Allow legacy namespace references with any namespace prefix.
        if reference.contains("::") {
            continue;
        }
        // Bare path without namespace -- this is a violation
        violations.push(CrossBoundaryViolation {
            node_name: node_name.clone(),
            reference: reference.clone(),
            reason: format!(
                "bare asset reference in package '{package_name}'; \
                 expected '{prefix}' prefix or 'assets://' scheme"
            ),
        });
    }

    violations
}

/// Extract all string values from a TOML table that look like asset references.
/// Returns `(node_name, reference)` pairs.
pub fn extract_asset_refs_from_node(
    node_name: &str,
    components: &toml::Table,
) -> Vec<(String, String)> {
    let mut refs = Vec::new();
    collect_string_refs(
        node_name,
        &toml::Value::Table(components.clone()),
        &mut refs,
    );
    refs
}

fn collect_string_refs(node_name: &str, value: &toml::Value, out: &mut Vec<(String, String)>) {
    match value {
        // Heuristic: asset references typically contain paths with slashes,
        // or use legacy/canonical asset URI schemes.
        toml::Value::String(s)
            if s.contains('/')
                || s.contains("::")
                || s.starts_with("assets://")
                || s.starts_with("project://")
                || s.starts_with("pkg://")
                || s.starts_with("builtin://") =>
        {
            out.push((node_name.to_string(), s.clone()));
        }
        toml::Value::String(_) => {}
        toml::Value::Table(table) => {
            for v in table.values() {
                collect_string_refs(node_name, v, out);
            }
        }
        toml::Value::Array(arr) => {
            for v in arr {
                collect_string_refs(node_name, v, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaced_key_isolation() {
        let mut project_reg = AssetRegistry::new();
        let project_id = project_reg.register("bloom_shader");

        let mut pkg_reg = AssetRegistry::new();
        let _pkg_id = pkg_reg.register("bloom_shader");

        merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg);

        let project_entry = project_reg.lookup_by_path("bloom_shader");
        let pkg_entry = project_reg.lookup_by_path("pixel-fx::bloom_shader");

        assert!(project_entry.is_some());
        assert!(pkg_entry.is_some());
        assert_ne!(project_entry.unwrap().id, pkg_entry.unwrap().id);
        assert_eq!(project_entry.unwrap().id, project_id);
    }

    #[test]
    fn merged_package_id_is_deterministic_from_package_key() {
        let mut project_reg = AssetRegistry::new();
        let mut pkg_reg = AssetRegistry::new();
        pkg_reg.register("effects/bloom.wgsl");

        merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg);

        let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
        let entry = project_reg
            .lookup_by_path("pixel-fx::effects/bloom.wgsl")
            .unwrap();
        assert_eq!(entry.id, key.deterministic_id());
        assert_eq!(project_reg.lookup_by_key(&key).unwrap().id, entry.id);
    }

    #[test]
    fn merge_does_not_overwrite_project_entries() {
        let mut project_reg = AssetRegistry::new();
        let original_id = project_reg.register("pixel-fx::custom_key");

        let mut pkg_reg = AssetRegistry::new();
        pkg_reg.register("custom_key");

        merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg);

        let entry = project_reg.lookup_by_path("pixel-fx::custom_key").unwrap();
        assert_eq!(entry.id, original_id);
    }

    #[test]
    fn merge_multiple_packages() {
        let mut project_reg = AssetRegistry::new();

        let mut pkg_a = AssetRegistry::new();
        pkg_a.register("effect.wgsl");

        let mut pkg_b = AssetRegistry::new();
        pkg_b.register("effect.wgsl");

        merge_package_assets(&mut project_reg, "pkg-a", &pkg_a);
        merge_package_assets(&mut project_reg, "pkg-b", &pkg_b);

        assert!(project_reg.lookup_by_path("pkg-a::effect.wgsl").is_some());
        assert!(project_reg.lookup_by_path("pkg-b::effect.wgsl").is_some());
        assert_ne!(
            project_reg.lookup_by_path("pkg-a::effect.wgsl").unwrap().id,
            project_reg.lookup_by_path("pkg-b::effect.wgsl").unwrap().id,
        );
    }

    #[test]
    fn empty_package_registry_no_op() {
        let mut project_reg = AssetRegistry::new();
        project_reg.register("existing");

        let pkg_reg = AssetRegistry::new();
        merge_package_assets(&mut project_reg, "empty-pkg", &pkg_reg);

        assert_eq!(project_reg.all_entries().len(), 1);
    }

    #[test]
    fn load_missing_registry_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        let reg = load_package_registry(dir.path()).unwrap();
        assert_eq!(reg.all_entries().len(), 0);
    }

    #[test]
    fn snapshot_merged_catalog_keys() {
        let mut project_reg = AssetRegistry::new();
        project_reg.register("player_model");
        project_reg.register("main_scene");

        let mut pkg_reg = AssetRegistry::new();
        pkg_reg.register("bloom_shader");
        pkg_reg.register("vignette_shader");

        merge_package_assets(&mut project_reg, "pixel-fx", &pkg_reg);

        let mut keys: Vec<&str> = project_reg
            .all_entries()
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        keys.sort();

        insta::assert_json_snapshot!("merged_catalog_keys", keys);
    }

    #[test]
    fn cross_boundary_bare_ref_is_violation() {
        let refs = vec![("player".to_string(), "textures/hero.png".to_string())];
        let violations = validate_cross_boundary_refs("pixel-fx", &refs);
        assert_eq!(violations.len(), 1);
        assert!(violations[0].reason.contains("pixel-fx"));
    }

    #[test]
    fn cross_boundary_namespaced_ref_is_ok() {
        let refs = vec![
            (
                "player".to_string(),
                "pixel-fx::textures/hero.png".to_string(),
            ),
            (
                "player".to_string(),
                "other-pkg::shared/effect.wgsl".to_string(),
            ),
        ];
        let violations = validate_cross_boundary_refs("pixel-fx", &refs);
        assert!(violations.is_empty());
    }

    #[test]
    fn cross_boundary_assets_scheme_is_ok() {
        let refs = vec![("player".to_string(), "assets://meshes/cube.glb".to_string())];
        let violations = validate_cross_boundary_refs("pixel-fx", &refs);
        assert!(violations.is_empty());
    }

    #[test]
    fn cross_boundary_canonical_package_refs_are_ok() {
        let refs = vec![
            (
                "player".to_string(),
                "pkg://pixel-fx/textures/hero.png".to_string(),
            ),
            ("player".to_string(), "builtin://meshes/cube".to_string()),
        ];
        let violations = validate_cross_boundary_refs("pixel-fx", &refs);
        assert!(violations.is_empty());
    }

    #[test]
    fn cross_boundary_empty_ref_is_ok() {
        let refs = vec![("player".to_string(), String::new())];
        let violations = validate_cross_boundary_refs("pixel-fx", &refs);
        assert!(violations.is_empty());
    }

    #[test]
    fn extract_refs_from_components() {
        let mut components = toml::Table::new();
        let mut mesh_renderer = toml::Table::new();
        mesh_renderer.insert(
            "mesh".to_string(),
            toml::Value::String("meshes/hero.glb".to_string()),
        );
        mesh_renderer.insert("enabled".to_string(), toml::Value::Boolean(true));
        components.insert(
            "MeshRenderer3D".to_string(),
            toml::Value::Table(mesh_renderer),
        );

        let refs = extract_asset_refs_from_node("player", &components);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].1, "meshes/hero.glb");
    }
}
