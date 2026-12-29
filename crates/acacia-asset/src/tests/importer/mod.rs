use alloc::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use acacia_core::AssetId;

use super::*;
use crate::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportExecuteRequest, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterBinding, ImporterImplementation, ImporterSettingField, ImporterSettingType,
    ImporterSettings, hash_bytes,
};

mod source_scope;

struct CopyImporter;

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new("test-copy", "1", "acacia-core", ["bin", "raw"])
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(&self, _request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = std::fs::read(request.source_path())?;
        let output_path = format!("{}/{}.out", request.output_dir(), request.asset_id());
        std::fs::create_dir_all(request.output_dir())?;
        let mut file = std::fs::File::create(&output_path)?;
        file.write_all(&source)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "acacia.loader.bytes",
            output_path,
            request
                .asset_dependencies()
                .iter()
                .map(ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[test]
fn progress_update_refuses_completed_beyond_total_and_names_both_values() {
    let error = ImportProgressUpdate::new("transcoding", 11, Some(10)).unwrap_err();

    let message = error.to_string();
    assert!(message.contains("11"));
    assert!(message.contains("10"));
}

#[test]
fn serialized_progress_update_refuses_completed_beyond_total() {
    let error = serde_json::from_value::<ImportProgressUpdate>(serde_json::json!({
        "stage": "transcoding",
        "completed": 11,
        "total": 10,
    }))
    .unwrap_err();

    assert!(error.to_string().contains("11"));
    assert!(error.to_string().contains("10"));
}

#[test]
fn a_progress_sink_is_not_cancelled_unless_it_says_otherwise() {
    assert!(!().is_cancelled());
}

fn execute_request(
    asset_id: AssetId,
    source_path: &str,
    output_dir: &str,
    source_key: AssetKey,
    mut asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
) -> ImportExecuteRequest {
    asset_ids_by_key.remove(&source_key);
    let dependencies = asset_ids_by_key
        .into_iter()
        .map(|(key, dependency)| ImportAssetDependency::new(dependency, None, vec![key.to_string()]).unwrap())
        .collect();
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(asset_id, source_key, hash_bytes(source_path.as_bytes())).unwrap(),
        Vec::new(),
        dependencies,
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "test-copy",
            "1",
            "test",
            "acacia-core",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    ImportExecuteRequest::new(identity, source_path, output_dir, "/project").unwrap()
}

#[test]
fn importer_analysis_contains_explicit_action_variant() {
    let importer = CopyImporter;
    let asset_id = AssetId::new();
    let source_key = AssetKey::project("assets/anything.bin").unwrap();
    let analysis = importer
        .analyze(
            &ImportAnalyzeRequest::new(
                asset_id,
                source_key.clone(),
                "/tmp/anything.bin",
                "/tmp",
                importer.settings_schema().defaults(),
                ImportTarget::default(),
                BTreeMap::from([(source_key, asset_id)]),
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(analysis.action_variant(), "1");
    assert!(analysis.source_inputs().is_empty());
}

#[test]
fn execute_request_can_be_created() {
    let id = AssetId::new();
    let request = execute_request(
        id,
        "/project/assets/test.bin",
        "/project/imports/staging",
        AssetKey::project("assets/test.bin").unwrap(),
        BTreeMap::new(),
    );
    assert_eq!(request.source_path(), "/project/assets/test.bin");
    assert_eq!(request.output_dir(), "/project/imports/staging");
    assert!(request.asset_dependencies().is_empty());
    assert_eq!(request.target().role(), crate::ImportRole::Editor);
}

#[test]
fn execute_request_output_path_joins_output_directory() {
    let id = AssetId::new();
    let request = execute_request(
        id,
        "/project/assets/src.bin",
        "/tmp/output",
        AssetKey::project("assets/src.bin").unwrap(),
        BTreeMap::new(),
    );
    assert_eq!(
        request.output_path(id),
        Path::new("/tmp/output")
            .join(format!("{id}.acaciadata"))
            .to_string_lossy()
            .to_string(),
        "output_path must be rooted in the private output directory"
    );
}

#[test]
fn execute_request_derives_subassets_without_registry_map_reuse() {
    let source_id = AssetId::new();
    let registered_subasset_id = AssetId::new();
    let source_key = AssetKey::project("assets/sprites/agent.png").unwrap();
    let subasset_key = source_key.with_subasset("sprite/idle_down_0").unwrap();
    let request = execute_request(
        source_id,
        "/project/assets/sprites/agent.png",
        "/tmp/output",
        source_key,
        BTreeMap::from([(subasset_key, registered_subasset_id)]),
    );

    assert_eq!(
        request.subasset_id("sprite/idle_down_0").unwrap(),
        AssetId::subasset(source_id, "sprite/idle_down_0")
    );
    assert_eq!(
        request.subasset_id("sprite/new_frame").unwrap(),
        AssetId::subasset(source_id, "sprite/new_frame")
    );
}

#[test]
fn execute_request_resolves_the_analysis_declared_canonical_reference() {
    let source_id = AssetId::new();
    let source_key = AssetKey::project("assets/models/hero.fbx").unwrap();
    let texture_id = AssetId::new();
    let texture_key = AssetKey::project("assets/textures/hair.png").unwrap();
    let request = execute_request(
        source_id,
        "/project/assets/models/hero.fbx",
        "/tmp/output",
        source_key,
        BTreeMap::from([(texture_key, texture_id)]),
    );

    assert_eq!(
        request.resolve_asset_reference("project://assets/textures/hair.png"),
        Some(texture_id)
    );
}

fn catalog_entry(id: &str, algorithm_identity: &str, package: &str, extensions: &[&str]) -> ImporterCatalogEntry {
    ImporterCatalogEntry::new(
        ImporterDeclaration::new(
            ImporterMetadata::new(id, algorithm_identity, package, extensions),
            ImporterSettingsSchema::empty(),
        )
        .unwrap(),
        ImporterImplementation::BuiltIn,
        "test-engine",
    )
    .unwrap()
}

#[test]
fn catalog_canonicalizes_extensions_and_importer_order() {
    let catalog = ImporterCatalog::new(vec![
        catalog_entry("z-importer", "z1", "package-z", &["TXT", "bin"]),
        catalog_entry("a-importer", "a1", "package-a", &["PNG"]),
    ])
    .unwrap();

    assert_eq!(catalog.importers()[0].metadata().id, "a-importer");
    assert_eq!(catalog.importers()[0].metadata().extensions, ["png"]);
    assert_eq!(catalog.importers()[1].metadata().extensions, ["bin", "txt"]);
}

#[test]
fn normalize_importer_extension_and_catalog_accept_optional_leading_dot() {
    assert_eq!(normalize_importer_extension(".CSV").as_deref(), Some("csv"));
    assert_eq!(normalize_importer_extension("tsv-1_2").as_deref(), Some("tsv-1_2"));
    assert_eq!(normalize_importer_extension(""), None);
    assert_eq!(normalize_importer_extension("."), None);
    assert_eq!(normalize_importer_extension("..csv"), None);
    assert_eq!(normalize_importer_extension(".tar.gz"), None);
    assert_eq!(normalize_importer_extension("tar.gz"), None);

    let declaration = ImporterDeclaration::new(
        ImporterMetadata::new("dotted", "1", "package", [".CSV", "tsv"]),
        ImporterSettingsSchema::empty(),
    )
    .expect("leading dot extension must normalize");
    assert_eq!(declaration.metadata().extensions, ["csv", "tsv"]);

    assert_eq!(
        ImporterDeclaration::new(
            ImporterMetadata::new("dup", "1", "package", [".CSV", "csv"]),
            ImporterSettingsSchema::empty(),
        )
        .unwrap_err(),
        ImporterCatalogError::DuplicateDeclaredExtension {
            id: "dup".to_string(),
            extension: "csv".to_string(),
        }
    );

    let entry = catalog_entry("dotted", "1", "package", &[".CSV", "tsv"])
        .with_editor_only_extensions(vec![".CSV".to_string()])
        .expect("editor-only extension accepts optional leading dot");
    assert_eq!(entry.editor_only_extensions(), ["csv"]);
}

#[test]
fn catalog_rejects_noncanonical_identity_and_ownership_conflicts() {
    assert_eq!(
        ImporterDeclaration::new(
            ImporterMetadata::new("Uppercase", "1", "package", ["bin"]),
            ImporterSettingsSchema::empty()
        )
        .unwrap_err(),
        ImporterCatalogError::MalformedId {
            id: "Uppercase".to_string()
        }
    );
    assert_eq!(
        ImporterDeclaration::new(
            ImporterMetadata::new("importer", "", "package", ["bin"]),
            ImporterSettingsSchema::empty()
        )
        .unwrap_err(),
        ImporterCatalogError::EmptyAlgorithmIdentity {
            id: "importer".to_string()
        }
    );
    assert_eq!(
        ImporterDeclaration::new(
            ImporterMetadata::new("importer", " v1 ", "package", ["bin"]),
            ImporterSettingsSchema::empty()
        )
        .unwrap_err(),
        ImporterCatalogError::NonCanonicalAlgorithmIdentity {
            id: "importer".to_string()
        }
    );
    assert!(matches!(
        ImporterCatalog::new(vec![
            catalog_entry("first", "1", "package", &["BIN"]),
            catalog_entry("second", "1", "package", &["bin"]),
        ]),
        Err(ImporterCatalogError::DuplicateExtensionOwner {
            extension,
            owner_id,
            contender_id,
        }) if extension == "bin" && owner_id == "first" && contender_id == "second"
    ));
}

fn registry_with_importer_binding(path: &str, importer_id: &str, settings: ImporterSettings) -> AssetRegistry {
    let mut registry = AssetRegistry::new();
    registry
        .register_imported_source(
            path,
            "acacia.image.texture",
            ImporterBinding::new(importer_id, settings).unwrap(),
        )
        .unwrap();
    registry
}

#[test]
fn tolerant_registry_validation_reports_unbound_importer_paths() {
    let catalog = ImporterCatalog::empty();
    let registry = registry_with_importer_binding("assets/hero.png", "image", ImporterSettings::empty());

    assert_eq!(
        catalog.validate_registry_tolerating_unbound(&registry).unwrap(),
        ["assets/hero.png"]
    );
}

#[test]
fn strict_registry_validation_still_rejects_unbound_importer() {
    let catalog = ImporterCatalog::empty();
    let registry = registry_with_importer_binding("assets/hero.png", "image", ImporterSettings::empty());

    let error = catalog.validate_registry(&registry).unwrap_err().to_string();
    assert!(error.contains("binds importer 'image', but its source is not importable"));
}

#[test]
fn tolerant_registry_validation_rejects_importer_ownership_mismatch() {
    let catalog = ImporterCatalog::new(vec![catalog_entry("other-image", "1", "other-package", &["png"])]).unwrap();
    let registry = registry_with_importer_binding("assets/hero.png", "image", ImporterSettings::empty());

    let error = catalog
        .validate_registry_tolerating_unbound(&registry)
        .unwrap_err()
        .to_string();
    assert!(error.contains("extension ownership belongs to 'other-image'"));
}

#[test]
fn tolerant_registry_validation_rejects_invalid_importer_settings() {
    let schema = ImporterSettingsSchema::new([(
        "srgb",
        ImporterSettingField::new(ImporterSettingType::Boolean, acacia_binary::Value::Boolean(true)).unwrap(),
    )])
    .unwrap();
    let catalog = ImporterCatalog::new(vec![
        ImporterCatalogEntry::new(
            ImporterDeclaration::new(ImporterMetadata::new("image", "1", "acacia-rendering", ["png"]), schema).unwrap(),
            ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();
    let registry = registry_with_importer_binding("assets/hero.png", "image", ImporterSettings::empty());

    let error = catalog
        .validate_registry_tolerating_unbound(&registry)
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid settings for importer 'image'"));
}

#[test]
fn default_settings_validation_checks_the_declared_schema() {
    let importer = CopyImporter;
    importer
        .validate_settings(&ImportValidateSettingsRequest {
            settings: ImporterSettings::empty(),
        })
        .expect("settings the empty schema declares");

    let settings = ImporterSettings::new([("unexpected", acacia_binary::Value::Boolean(true))]).unwrap();
    let error = importer
        .validate_settings(&ImportValidateSettingsRequest { settings })
        .unwrap_err();
    assert_eq!(error.to_string(), "import error: unknown importer setting $.unexpected");
}

#[test]
fn materializing_registry_defaults_fills_omitted_optional_settings_of_project_sources() {
    let schema = ImporterSettingsSchema::new([(
        "srgb",
        ImporterSettingField::optional(ImporterSettingField::boolean(true)),
    )])
    .unwrap();
    let catalog = ImporterCatalog::new(vec![
        ImporterCatalogEntry::new(
            ImporterDeclaration::new(ImporterMetadata::new("image", "1", "acacia-rendering", ["png"]), schema).unwrap(),
            ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();
    let mut registry = registry_with_importer_binding("assets/hero.png", "image", ImporterSettings::empty());

    assert_eq!(catalog.materialize_registry_defaults(&mut registry).unwrap(), 1);
    let binding = registry
        .lookup_by_path("assets/hero.png")
        .and_then(RegistryEntry::importer)
        .expect("importer binding");
    assert_eq!(binding.importer_id(), "image");
    assert_eq!(
        binding.settings().get("srgb"),
        Some(&acacia_binary::Value::Boolean(true))
    );
    assert_eq!(catalog.materialize_registry_defaults(&mut registry).unwrap(), 0);
}

#[test]
fn managed_importer_settings_survive_renamed_and_incompatible_fields_while_builtins_stay_strict() {
    let schema = ImporterSettingsSchema::new([
        (
            "scale",
            ImporterSettingField::float(1.5, Some(0.1), Some(10.0)).unwrap(),
        ),
        ("mode", ImporterSettingField::choice("Fast", &["Fast", "Best"]).unwrap()),
    ])
    .unwrap();
    let stored = ImporterSettings::new([
        ("old_name", acacia_binary::Value::Integer(42)),
        ("mode", acacia_binary::Value::String("RemovedMode".to_owned())),
    ])
    .unwrap();

    let managed_catalog = ImporterCatalog::new(vec![
        ImporterCatalogEntry::new(
            ImporterDeclaration::new(
                ImporterMetadata::new("acme.custom", "1", "acme-pkg", ["custom"]),
                schema.clone(),
            )
            .unwrap(),
            ImporterImplementation::Managed {
                assembly_sha256: crate::hash_bytes(b"asm"),
            },
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();
    let mut managed_registry = registry_with_importer_binding("assets/item.custom", "acme.custom", stored.clone());
    assert!(
        managed_catalog.validate_registry(&managed_registry).is_ok(),
        "managed importer assets must not break project validation on renamed/changed setting fields"
    );
    assert_eq!(
        managed_catalog
            .materialize_registry_defaults(&mut managed_registry)
            .unwrap(),
        1
    );
    let reconciled = managed_registry
        .lookup_by_path("assets/item.custom")
        .and_then(RegistryEntry::importer)
        .expect("managed binding")
        .settings();
    assert_eq!(reconciled.get("old_name"), None);
    assert_eq!(reconciled.get("scale"), Some(&acacia_binary::Value::Float(1.5)));
    assert_eq!(
        reconciled.get("mode"),
        Some(&acacia_binary::Value::String("Fast".to_owned()))
    );

    let builtin_catalog = ImporterCatalog::new(vec![
        ImporterCatalogEntry::new(
            ImporterDeclaration::new(
                ImporterMetadata::new("acme.builtin", "1", "acacia-core", ["custom"]),
                schema,
            )
            .unwrap(),
            ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();
    let builtin_registry = registry_with_importer_binding("assets/item.custom", "acme.builtin", stored);
    assert!(
        builtin_catalog.validate_registry(&builtin_registry).is_err(),
        "built-in importers must stay strict on unknown/invalid settings"
    );
}

#[test]
fn materialize_registry_defaults_reporting_reports_dropped_managed_fields_and_leaves_unloaded_importers_untouched() {
    let schema = ImporterSettingsSchema::new([
        ("added", ImporterSettingField::boolean(true)),
        (
            "scale",
            ImporterSettingField::float(2.0, Some(0.5), Some(10.0)).unwrap(),
        ),
        (
            "nested",
            ImporterSettingField::new(
                ImporterSettingType::Object {
                    fields: BTreeMap::from([(
                        "limit".to_owned(),
                        ImporterSettingType::Integer {
                            minimum: Some(1),
                            maximum: Some(8),
                        },
                    )]),
                },
                acacia_binary::Value::Table(BTreeMap::from([("limit".to_owned(), acacia_binary::Value::Integer(4))])),
            )
            .unwrap(),
        ),
    ])
    .unwrap();
    let stored = ImporterSettings::new([
        ("renamed", acacia_binary::Value::String("gone".to_owned())),
        ("scale", acacia_binary::Value::Float(99.0)),
        (
            "nested",
            acacia_binary::Value::Table(BTreeMap::from([
                ("old_nested".to_owned(), acacia_binary::Value::Boolean(false)),
                ("limit".to_owned(), acacia_binary::Value::String("bad".to_owned())),
            ])),
        ),
    ])
    .unwrap();
    let unloaded_stored = ImporterSettings::new([("keep_me", acacia_binary::Value::Integer(7))]).unwrap();

    let catalog = ImporterCatalog::new(vec![
        ImporterCatalogEntry::new(
            ImporterDeclaration::new(
                ImporterMetadata::new("acme.custom", "1", "acme-pkg", ["custom"]),
                schema,
            )
            .unwrap(),
            ImporterImplementation::Managed {
                assembly_sha256: crate::hash_bytes(b"asm"),
            },
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();
    let mut registry = AssetRegistry::new();
    let managed_id = registry
        .register_imported_source(
            "assets/item.custom",
            "Text",
            crate::ImporterBinding::new("acme.custom", stored).unwrap(),
        )
        .unwrap();
    let unloaded_id = registry
        .register_imported_source(
            "assets/other.unloaded",
            "Text",
            crate::ImporterBinding::new("acme.unloaded", unloaded_stored.clone()).unwrap(),
        )
        .unwrap();

    let (updated, dropped) = catalog.materialize_registry_defaults_reporting(&mut registry).unwrap();
    assert_eq!(updated, 1);
    let dropped_fields: Vec<&str> = dropped.iter().map(|item| item.field.as_str()).collect();
    assert_eq!(
        dropped_fields,
        vec!["renamed", "nested.old_nested", "nested.limit", "scale"],
        "missing newly added field must not appear in dropped; renamed/invalid fields must"
    );
    assert!(dropped.iter().all(|item| item.asset_path == "assets/item.custom"));
    assert!(dropped.iter().all(|item| item.importer_id == "acme.custom"));

    let managed_settings = registry
        .lookup(managed_id)
        .and_then(RegistryEntry::importer)
        .unwrap()
        .settings();
    assert_eq!(
        managed_settings.get("added"),
        Some(&acacia_binary::Value::Boolean(true))
    );
    assert_eq!(managed_settings.get("scale"), Some(&acacia_binary::Value::Float(2.0)));
    assert_eq!(
        registry
            .lookup(unloaded_id)
            .and_then(RegistryEntry::importer)
            .unwrap()
            .settings(),
        &unloaded_stored,
        "an unloaded managed importer's asset settings must stay untouched"
    );

    let (second_updated, second_dropped) = catalog.materialize_registry_defaults_reporting(&mut registry).unwrap();
    assert_eq!(second_updated, 0);
    assert!(second_dropped.is_empty());
}
