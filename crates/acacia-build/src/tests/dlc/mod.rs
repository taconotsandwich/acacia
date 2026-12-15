use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use acacia_core::{AssetId, PackCompression};
use acacia_loader::{CatalogEntry, GroupDescriptor, GroupId};

fn write_toml_catalog(dir: &Path, name: &str, entries: &[CatalogEntry]) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut s = String::new();

    s.push_str(&format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n"
    ));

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
        compression: PackCompression::None,
        always_loaded: false,
    }];
    let bytes = acacia_loader::BinaryCatalog::encode(entries, &groups).unwrap();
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
            base_type, dlc_type, ..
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

    let has_type_mismatch = errors.iter().any(|e| matches!(e, ValidationError::TypeMismatch { .. }));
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

    let err = validate_dlc(&path, &path).unwrap_err();
    assert!(
        matches!(
            err,
            crate::error::BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::UnsupportedCatalogFormat { path: err_path }
                        if *err_path == path
                )
        ),
        "unexpected error: {err:?}"
    );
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
