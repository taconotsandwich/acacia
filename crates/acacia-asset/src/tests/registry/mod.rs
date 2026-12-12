use crate::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use acacia_binary::Value;
use acacia_core::AssetId;

use super::*;
use crate::importer_settings::{ImporterSettingField, ImporterSettingType, ImporterSettingsSchema};

fn register(registry: &mut AssetRegistry, path: &str) -> AssetId {
    registry
        .register_authored_source(path, crate::asset_type_for_path(path))
        .unwrap()
}

fn binding(importer_id: &str) -> ImporterBinding {
    ImporterBinding::new(importer_id, ImporterSettings::empty()).unwrap()
}

#[test]
fn imported_registry_round_trip_preserves_binding() {
    let toml_str = &*format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "assets/meshes/hero.glb"
key = "project://assets/meshes/hero.glb"
type_name = "acacia.mesh.mesh"
labels = []

[assets.importer]
importer_id = "gltf"

[assets.importer.settings]
"#
    );
    let registry = AssetRegistry::from_toml(toml_str).expect("parse");
    let serialized = registry.to_toml().expect("serialize");
    let registry2 = AssetRegistry::from_toml(&serialized).expect("re-parse");
    assert_eq!(registry.all_entries(), registry2.all_entries());
    assert_eq!(
        registry2.all_entries()[0]
            .importer
            .as_ref()
            .map(ImporterBinding::importer_id),
        Some("gltf")
    );
}

#[test]
fn register_new_asset_creates_entry_with_unique_id() {
    let mut registry = AssetRegistry::new();
    let id1 = register(&mut registry, "assets/textures/a.png");
    let id2 = register(&mut registry, "assets/textures/b.png");
    assert_ne!(id1, id2);
    assert_eq!(registry.all_entries().len(), 2);
}

#[test]
fn lookups_return_registered_identity() {
    let mut registry = AssetRegistry::new();
    let id = register(&mut registry, "assets/audio/ambient.ogg");
    let by_id = registry.lookup(id).expect("by id");
    let by_path = registry.lookup_by_path("assets/audio/ambient.ogg").expect("by path");
    let key = AssetKey::project("assets/audio/ambient.ogg").unwrap();
    let by_key = registry.lookup_by_key(&key).expect("by key");
    assert_eq!(by_id.id, by_path.id);
    assert_eq!(by_id.id, by_key.id);
}

#[test]
fn remove_reindexes_remaining_id_path_and_key_lookups() {
    let mut registry = AssetRegistry::new();
    let first_id = register(&mut registry, "assets/textures/first.png");
    let removed_id = register(&mut registry, "assets/textures/removed.png");
    let last_id = register(&mut registry, "assets/textures/last.png");

    let removed = registry.remove(removed_id).expect("removed entry");

    assert_eq!(removed.id, removed_id);
    assert!(registry.lookup(removed_id).is_none());
    for (id, path) in [
        (first_id, "assets/textures/first.png"),
        (last_id, "assets/textures/last.png"),
    ] {
        assert_eq!(registry.lookup(id).map(|entry| entry.path.as_str()), Some(path));
        assert_eq!(registry.lookup_by_path(path).map(|entry| entry.id), Some(id));
    }
}

#[test]
fn duplicate_authored_registration_returns_same_id() {
    let mut registry = AssetRegistry::new();
    let id1 = register(&mut registry, "assets/styles/site.css");
    let id2 = register(&mut registry, "assets/styles/site.css");
    assert_eq!(id1, id2);
    assert_eq!(registry.all_entries().len(), 1);
}

#[test]
fn empty_registry_round_trip() {
    let registry = AssetRegistry::new();
    let toml_str = registry.to_toml().expect("serialize");
    let registry2 = AssetRegistry::from_toml(&toml_str).expect("parse");
    assert!(registry2.all_entries().is_empty());
}

#[test]
fn registry_from_another_schema_version_is_refused() {
    const UNSUPPORTED: u32 = REGISTRY_SCHEMA + 1;
    let source = format!("schema = {UNSUPPORTED}\nassets = []\n");
    let Err(error) = AssetRegistry::from_toml(&source) else {
        panic!("only registry schema {REGISTRY_SCHEMA} is supported");
    };
    assert!(matches!(
        error,
        AssetRegistryError::UnsupportedSchema {
            version: UNSUPPORTED,
            expected: REGISTRY_SCHEMA,
            ..
        }
    ));
    assert_eq!(
        error.to_string(),
        format!("asset registry: unsupported version {UNSUPPORTED}; expected {REGISTRY_SCHEMA}")
    );
}

#[test]
fn canonical_serialization_ignores_entry_and_label_insertion_order() {
    let first = AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440001"
path = "assets/z.bin"
key = "project://assets/z.bin"
type_name = "Binary"
labels = ["beta", "alpha", "alpha"]

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "assets/a.bin"
key = "project://assets/a.bin"
type_name = "Binary"
labels = ["stable"]
"#
    ))
    .expect("first registry");
    let second = AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "assets/a.bin"
key = "project://assets/a.bin"
type_name = "Binary"
labels = ["stable"]

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440001"
path = "assets/z.bin"
key = "project://assets/z.bin"
type_name = "Binary"
labels = ["alpha", "beta"]
"#
    ))
    .expect("second registry");
    let first = first.to_toml().expect("first canonical registry");
    let second = second.to_toml().expect("second canonical registry");
    assert_eq!(first, second);
    assert_eq!(
        crate::hash_bytes(first.as_bytes()),
        crate::hash_bytes(second.as_bytes())
    );
}

#[test]
fn imported_source_reregistration_updates_type_and_preserves_custom_settings() {
    let schema = ImporterSettingsSchema::new([(
        "srgb",
        ImporterSettingField::new(ImporterSettingType::Boolean, Value::Boolean(true)).unwrap(),
    )])
    .unwrap();
    let custom = ImporterSettings::new([("srgb", Value::Boolean(false))]).unwrap();
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_imported_source(
            "assets/textures/rock.png",
            "TextureSource",
            ImporterBinding::new("image", custom.clone()).unwrap(),
        )
        .unwrap();

    let same_id = registry
        .register_imported_source(
            "assets/textures/rock.png",
            "acacia.image.texture",
            ImporterBinding::new("image", schema.defaults()).unwrap(),
        )
        .unwrap();

    assert_eq!(same_id, id);
    let entry = registry.lookup(id).unwrap();
    assert_eq!(entry.type_name, "acacia.image.texture");
    assert_eq!(entry.importer.as_ref().unwrap().settings(), &custom);
}

#[test]
fn replacing_complete_settings_validates_and_persists() {
    let schema = ImporterSettingsSchema::new([(
        "srgb",
        ImporterSettingField::new(ImporterSettingType::Boolean, Value::Boolean(true)).unwrap(),
    )])
    .unwrap();
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_imported_source(
            "assets/textures/rock.png",
            "acacia.image.texture",
            ImporterBinding::new("image", schema.defaults()).unwrap(),
        )
        .unwrap();
    let custom = ImporterSettings::new([("srgb", Value::Boolean(false))]).unwrap();
    let catalog = crate::ImporterCatalog::new(vec![
        crate::ImporterCatalogEntry::new(
            crate::ImporterDeclaration::new(
                crate::ImporterMetadata::new("image", "test", "acacia-rendering", ["png"], crate::ImportStage::Source),
                schema,
            )
            .unwrap(),
            crate::ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .unwrap(),
    ])
    .unwrap();

    catalog
        .replace_registry_importer_settings(&mut registry, id, custom.clone())
        .unwrap();
    let persisted = AssetRegistry::from_toml(&registry.to_toml().unwrap()).unwrap();

    assert_eq!(
        persisted.lookup(id).unwrap().importer.as_ref().unwrap().settings(),
        &custom
    );
}

#[test]
fn generated_subasset_uses_source_identity_without_importer_binding() {
    let mut registry = AssetRegistry::new();
    let source_id = registry
        .register_imported_source("assets/models/hero.glb", "acacia.asset.model", binding("gltf"))
        .unwrap();
    let subasset_id = registry
        .register_generated_subasset(source_id, "mesh/Body", "acacia.mesh.mesh")
        .unwrap();

    assert!(registry.lookup(source_id).unwrap().importer.is_some());
    assert_eq!(subasset_id, AssetId::subasset(source_id, "mesh/Body"));
    assert_eq!(
        registry.lookup(subasset_id).unwrap().path,
        "assets/models/hero.glb#mesh/Body"
    );
    assert!(registry.lookup(subasset_id).unwrap().importer.is_none());
}

#[test]
fn persisted_generated_subasset_requires_imported_source_and_derived_identity() {
    let source_id = AssetId::new();
    let fragment = "mesh/Body";
    let subasset_id = AssetId::subasset(source_id, fragment);
    let valid = format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{source_id}"
path = "assets/models/hero.glb"
key = "project://assets/models/hero.glb"
type_name = "acacia.asset.model"

[assets.importer]
importer_id = "gltf"

[assets.importer.settings]

[[assets]]
id = "{subasset_id}"
path = "assets/models/hero.glb#{fragment}"
key = "project://assets/models/hero.glb#{fragment}"
type_name = "acacia.mesh.mesh"
"#
    );
    AssetRegistry::from_toml(&valid).expect("valid generated subasset registry");

    let wrong_id = AssetId::new();
    let invalid = valid.replace(&subasset_id.to_string(), &wrong_id.to_string());
    assert!(matches!(
        AssetRegistry::from_toml(&invalid),
        Err(AssetRegistryError::Import(message)) if message.contains("expected")
    ));
}

#[test]
fn registry_serialization_revalidates_generated_subasset_identity() {
    let mut registry = AssetRegistry::new();
    let source_id = registry
        .register_imported_source("assets/models/hero.glb", "acacia.asset.model", binding("gltf"))
        .unwrap();
    let subasset_id = registry
        .register_generated_subasset(source_id, "mesh/Body", "acacia.mesh.mesh")
        .unwrap();
    let index = registry.by_id[&subasset_id];
    registry.entries[index].id = AssetId::new();

    assert!(matches!(
        registry.to_toml(),
        Err(AssetRegistryError::Import(message)) if message.contains("expected")
    ));
}

#[test]
fn package_registration_preserves_deterministic_identity() {
    let mut registry = AssetRegistry::new();
    let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
    let id = key.deterministic_id();
    let registered = registry
        .register_package_asset("pkg://pixel-fx/effects/bloom.wgsl", key.clone(), "acacia.shader.shader")
        .unwrap();
    assert_eq!(registered, id);
    assert_eq!(registry.lookup_by_key(&key).unwrap().id, id);
    assert!(registry.lookup(id).unwrap().importer.is_none());
}

#[test]
fn catalog_entry_metadata_snapshot() {
    use uuid::Uuid;

    let id = AssetId::from_uuid(Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").expect("parse fixed uuid"));
    let entry = RegistryEntry {
        id,
        path: "assets/textures/hero_diffuse.png".to_string(),
        key: AssetKey::project("assets/textures/hero_diffuse.png").unwrap(),
        type_name: "acacia.image.texture".to_string(),
        labels: Vec::new(),
        importer: Some(binding("image")),
        file_id: None,
    };

    insta::assert_json_snapshot!("registry_entry_metadata", entry);
}

#[test]
fn canonical_path_is_required_for_semantic_registration() {
    let mut registry = AssetRegistry::new();
    let result = registry.register_authored_source("textures/rock.png", "acacia.image.texture");
    assert!(matches!(result, Err(AssetRegistryError::InvalidAssetKey(_))));
}

#[test]
fn persisted_path_matches_canonical_key_path() {
    let source = &*format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "assets/textures/rock.png"
key = "project://assets/textures/rock.png"
type_name = "acacia.image.texture"
"#
    );
    let registry = AssetRegistry::from_toml(source).unwrap();
    assert_eq!(
        registry.all_entries()[0].key.as_str(),
        "project://assets/textures/rock.png"
    );
}

#[test]
fn imported_source_reregistration_refuses_another_importer() {
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_imported_source("assets/textures/rock.png", "acacia.image.texture", binding("image"))
        .unwrap();

    let error = registry
        .register_imported_source("assets/textures/rock.png", "acacia.other.texture", binding("other"))
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "import error: asset 'assets/textures/rock.png' is owned by importer 'image', not 'other'"
    );
    let entry = registry.lookup(id).unwrap();
    assert_eq!(entry.path(), "assets/textures/rock.png");
    assert_eq!(entry.type_name(), "acacia.image.texture");
    assert_eq!(entry.importer().map(ImporterBinding::importer_id), Some("image"));
}

#[test]
fn retargeting_a_project_source_moves_its_subassets_and_keeps_their_ids() {
    let mut registry = AssetRegistry::new();
    let source = registry
        .register_imported_source("assets/models/hero.glb", "acacia.asset.model", binding("gltf"))
        .unwrap();
    let mesh = registry
        .register_generated_subasset(source, "mesh/Body", "acacia.mesh.mesh")
        .unwrap();
    let unrelated = register(&mut registry, "assets/models/villain.glb");

    registry
        .retarget_project_source(source, "assets/characters/hero.glb")
        .unwrap();

    for (id, path) in [
        (source, "assets/characters/hero.glb"),
        (mesh, "assets/characters/hero.glb#mesh/Body"),
        (unrelated, "assets/models/villain.glb"),
    ] {
        assert_eq!(registry.lookup(id).map(RegistryEntry::path), Some(path));
        assert_eq!(registry.lookup_by_path(path).map(RegistryEntry::id), Some(id));
        let key = AssetKey::project(path).unwrap();
        assert_eq!(registry.lookup_by_key(&key).map(RegistryEntry::id), Some(id));
    }
    assert!(registry.lookup_by_path("assets/models/hero.glb").is_none());
    assert!(registry.lookup_by_path("assets/models/hero.glb#mesh/Body").is_none());
}
