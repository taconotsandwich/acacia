use std::fmt;
use std::path::Path;

use acacia_core::AssetId;
use acacia_loader::{BinaryCatalog, Catalog, TomlCatalog};

use crate::error::BuildError;

// ---------------------------------------------------------------------------
// ValidationError
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum ValidationError {
    TypeMismatch {
        asset_id: AssetId,
        key: Option<String>,
        base_type: String,
        dlc_type: String,
    },
    UnsatisfiedDependency {
        asset_id: AssetId,
        key: Option<String>,
        missing_dep: AssetId,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValidationError::TypeMismatch {
                asset_id,
                key,
                base_type,
                dlc_type,
            } => {
                let label = key
                    .as_deref()
                    .map(|k| format!(" (key: {k})"))
                    .unwrap_or_default();
                write!(
                    f,
                    "type mismatch for asset {asset_id}{label}: base has \"{base_type}\", DLC has \"{dlc_type}\""
                )
            }
            ValidationError::UnsatisfiedDependency {
                asset_id,
                key,
                missing_dep,
            } => {
                let label = key
                    .as_deref()
                    .map(|k| format!(" (key: {k})"))
                    .unwrap_or_default();
                write!(
                    f,
                    "unsatisfied dependency for asset {asset_id}{label}: depends on {missing_dep} which exists in neither base nor DLC"
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Loading helpers
// ---------------------------------------------------------------------------

fn load_catalog(path: &Path) -> Result<Box<dyn Catalog>, BuildError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    match ext {
        "toml" => {
            let content = std::fs::read_to_string(path)?;
            let catalog = TomlCatalog::from_toml(&content).map_err(|e| {
                BuildError::Other(format!("failed to parse catalog {}: {e}", path.display()))
            })?;
            Ok(Box::new(catalog))
        }
        "bin" => {
            let bytes = std::fs::read(path)?;
            let catalog = BinaryCatalog::from_bytes(&bytes)?;
            Ok(Box::new(catalog))
        }
        _ => Err(BuildError::Other(format!(
            "unsupported catalog format for {}: expected .toml or .bin",
            path.display()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

pub fn validate_dlc(dlc_path: &Path, base_path: &Path) -> Result<Vec<ValidationError>, BuildError> {
    let base = load_catalog(base_path)?;
    let dlc = load_catalog(dlc_path)?;

    let mut errors = Vec::new();

    for entry in dlc.all_entries() {
        let first_key = entry.keys.first().cloned();

        // Check type mismatch: if this asset exists in the base, the types must agree.
        if let Some(base_entry) = base.resolve_id(entry.asset_id) {
            if base_entry.type_name != entry.type_name {
                errors.push(ValidationError::TypeMismatch {
                    asset_id: entry.asset_id,
                    key: first_key.clone(),
                    base_type: base_entry.type_name.clone(),
                    dlc_type: entry.type_name.clone(),
                });
            }
        }

        // Check all dependencies are satisfiable (exist in base or DLC).
        for &dep in &entry.dependencies {
            if dlc.resolve_id(dep).is_none() && base.resolve_id(dep).is_none() {
                errors.push(ValidationError::UnsatisfiedDependency {
                    asset_id: entry.asset_id,
                    key: first_key.clone(),
                    missing_dep: dep,
                });
            }
        }
    }

    Ok(errors)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::{CatalogEntry, Compression, GroupDescriptor, GroupId};

    fn write_toml_catalog(dir: &Path, name: &str, entries: &[CatalogEntry]) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut s = String::new();

        s.push_str(
            "schema = 1\n\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n",
        );

        for e in entries {
            s.push_str(&format!(
                "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n",
                e.asset_id, e.type_name,
            ));

            if !e.dependencies.is_empty() {
                let deps: Vec<String> = e.dependencies.iter().map(|d| format!("\"{d}\"")).collect();
                s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
            }
            if !e.keys.is_empty() {
                let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{k}\"")).collect();
                s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
            }
            s.push('\n');
        }

        std::fs::write(&path, &s).unwrap();
        path
    }

    fn write_bin_catalog(dir: &Path, name: &str, entries: &[CatalogEntry]) -> std::path::PathBuf {
        let path = dir.join(name);
        let groups = vec![GroupDescriptor {
            id: GroupId(1),
            file: "group.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        }];
        let bytes = acacia_loader::BinaryCatalog::encode(entries, &groups);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn entry(id: AssetId, type_name: &str, deps: Vec<AssetId>, keys: Vec<&str>) -> CatalogEntry {
        CatalogEntry {
            asset_id: id,
            type_name: type_name.to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: deps,
            keys: keys.into_iter().map(String::from).collect(),
            labels: vec![],
        }
    }

    #[test]
    fn valid_dlc_no_errors() {
        let dir = tempfile::tempdir().unwrap();
        let base_id = AssetId::new();
        let dlc_id = AssetId::new();

        let base_path = write_toml_catalog(
            dir.path(),
            "base.toml",
            &[entry(
                base_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/textures/hero.png"],
            )],
        );
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[entry(
                dlc_id,
                "acacia.mesh.mesh",
                vec![base_id],
                vec!["project://assets/meshes/sword.mesh"],
            )],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert!(errors.is_empty(), "expected no errors, got: {errors:?}");
    }

    #[test]
    fn type_mismatch_detected() {
        let dir = tempfile::tempdir().unwrap();
        let shared_id = AssetId::new();

        let base_path = write_toml_catalog(
            dir.path(),
            "base.toml",
            &[entry(
                shared_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/shared/asset"],
            )],
        );
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[entry(
                shared_id,
                "acacia.mesh.mesh",
                vec![],
                vec!["project://assets/shared/asset"],
            )],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0],
            ValidationError::TypeMismatch {
                asset_id: shared_id,
                key: Some("project://assets/shared/asset".to_string()),
                base_type: "acacia.image.texture".to_string(),
                dlc_type: "acacia.mesh.mesh".to_string(),
            }
        );
    }

    #[test]
    fn unsatisfied_dependency_detected() {
        let dir = tempfile::tempdir().unwrap();
        let base_id = AssetId::new();
        let dlc_id = AssetId::new();
        let missing_id = AssetId::new();

        let base_path = write_toml_catalog(
            dir.path(),
            "base.toml",
            &[entry(
                base_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/textures/base.png"],
            )],
        );
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[entry(
                dlc_id,
                "acacia.mesh.mesh",
                vec![missing_id],
                vec!["project://assets/meshes/broken.mesh"],
            )],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0],
            ValidationError::UnsatisfiedDependency {
                asset_id: dlc_id,
                key: Some("project://assets/meshes/broken.mesh".to_string()),
                missing_dep: missing_id,
            }
        );
    }

    #[test]
    fn cross_catalog_dependency_satisfied() {
        let dir = tempfile::tempdir().unwrap();
        let base_id = AssetId::new();
        let dlc_id_1 = AssetId::new();
        let dlc_id_2 = AssetId::new();

        let base_path = write_toml_catalog(
            dir.path(),
            "base.toml",
            &[entry(
                base_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/textures/hero.png"],
            )],
        );
        // dlc_id_1 depends on base_id (cross-catalog), dlc_id_2 depends on dlc_id_1 (within DLC).
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[
                entry(
                    dlc_id_1,
                    "Material",
                    vec![base_id],
                    vec!["project://assets/materials/sword.mat"],
                ),
                entry(
                    dlc_id_2,
                    "acacia.mesh.mesh",
                    vec![dlc_id_1],
                    vec!["project://assets/meshes/sword.mesh"],
                ),
            ],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert!(errors.is_empty(), "expected no errors, got: {errors:?}");
    }

    #[test]
    fn binary_catalog_format_supported() {
        let dir = tempfile::tempdir().unwrap();
        let base_id = AssetId::new();
        let dlc_id = AssetId::new();

        let base_path = write_bin_catalog(
            dir.path(),
            "base.bin",
            &[entry(
                base_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/textures/hero.png"],
            )],
        );
        let dlc_path = write_bin_catalog(
            dir.path(),
            "dlc.bin",
            &[entry(
                dlc_id,
                "acacia.mesh.mesh",
                vec![base_id],
                vec!["project://assets/meshes/sword.mesh"],
            )],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert!(errors.is_empty(), "expected no errors, got: {errors:?}");
    }

    #[test]
    fn mixed_formats_toml_and_binary() {
        let dir = tempfile::tempdir().unwrap();
        let shared_id = AssetId::new();

        let base_path = write_bin_catalog(
            dir.path(),
            "base.bin",
            &[entry(
                shared_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/shared/asset"],
            )],
        );
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[entry(
                shared_id,
                "acacia.mesh.mesh",
                vec![],
                vec!["project://assets/shared/asset"],
            )],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert_eq!(errors.len(), 1);
        match &errors[0] {
            ValidationError::TypeMismatch {
                base_type,
                dlc_type,
                ..
            } => {
                assert_eq!(base_type, "acacia.image.texture");
                assert_eq!(dlc_type, "acacia.mesh.mesh");
            }
            other => panic!("expected TypeMismatch, got: {other}"),
        }
    }

    #[test]
    fn multiple_errors_reported() {
        let dir = tempfile::tempdir().unwrap();
        let shared_id = AssetId::new();
        let dlc_id = AssetId::new();
        let missing_id = AssetId::new();

        let base_path = write_toml_catalog(
            dir.path(),
            "base.toml",
            &[entry(
                shared_id,
                "acacia.image.texture",
                vec![],
                vec!["project://assets/shared/asset"],
            )],
        );
        // Two errors: type mismatch on shared_id, and unsatisfied dep on dlc_id.
        let dlc_path = write_toml_catalog(
            dir.path(),
            "dlc.toml",
            &[
                entry(
                    shared_id,
                    "acacia.mesh.mesh",
                    vec![],
                    vec!["project://assets/shared/asset"],
                ),
                entry(
                    dlc_id,
                    "Material",
                    vec![missing_id],
                    vec!["project://assets/materials/bad.mat"],
                ),
            ],
        );

        let errors = validate_dlc(&dlc_path, &base_path).unwrap();
        assert_eq!(errors.len(), 2);

        let has_type_mismatch = errors
            .iter()
            .any(|e| matches!(e, ValidationError::TypeMismatch { .. }));
        let has_unsatisfied = errors
            .iter()
            .any(|e| matches!(e, ValidationError::UnsatisfiedDependency { .. }));
        assert!(has_type_mismatch, "expected a TypeMismatch error");
        assert!(has_unsatisfied, "expected an UnsatisfiedDependency error");
    }

    #[test]
    fn unsupported_extension_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.json");
        std::fs::write(&path, "{}").unwrap();

        let result = validate_dlc(&path, &path);
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("unsupported catalog format"));
    }

    #[test]
    fn display_type_mismatch() {
        let id = AssetId::new();
        let err = ValidationError::TypeMismatch {
            asset_id: id,
            key: Some("meshes/hero.mesh".to_string()),
            base_type: "acacia.image.texture".to_string(),
            dlc_type: "acacia.mesh.mesh".to_string(),
        };
        let msg = err.to_string();
        assert!(msg.contains("type mismatch"));
        assert!(msg.contains("meshes/hero.mesh"));
        assert!(msg.contains("acacia.image.texture"));
        assert!(msg.contains("acacia.mesh.mesh"));
    }

    #[test]
    fn display_unsatisfied_dependency() {
        let id = AssetId::new();
        let missing = AssetId::new();
        let err = ValidationError::UnsatisfiedDependency {
            asset_id: id,
            key: None,
            missing_dep: missing,
        };
        let msg = err.to_string();
        assert!(msg.contains("unsatisfied dependency"));
        assert!(msg.contains(&missing.to_string()));
    }
}
