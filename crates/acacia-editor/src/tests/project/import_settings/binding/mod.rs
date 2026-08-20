use acacia_asset::{
    AssetRegistry, ImportStage, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
    ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
};

use super::resolve_binding;

fn catalog() -> ImporterCatalog {
    let declaration = ImporterDeclaration::new(
        ImporterMetadata::new(
            "image",
            "test-image",
            "acacia-test",
            ["png"],
            ImportStage::Source,
        ),
        ImporterSettingsSchema::empty(),
    )
    .unwrap();
    let entry = ImporterCatalogEntry::new(
        declaration,
        ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .unwrap();
    ImporterCatalog::new(vec![entry]).unwrap()
}

#[test]
fn authored_and_generated_assets_without_bindings_have_no_import_settings() {
    let catalog = catalog();
    let mut registry = AssetRegistry::new();
    let authored_id = registry
        .register_authored_source("assets/materials/paint.acaciadata", "Material")
        .unwrap();
    assert!(
        resolve_binding(&catalog, registry.lookup(authored_id).unwrap())
            .unwrap()
            .is_none()
    );

    let imported_id = catalog
        .register_imported_source(&mut registry, "assets/textures/hero.png", "Texture2D")
        .unwrap();
    let generated_id = registry
        .register_generated_subasset(imported_id, "sprite", "acacia.render2d.sprite")
        .unwrap();
    assert!(
        resolve_binding(&catalog, registry.lookup(generated_id).unwrap())
            .unwrap()
            .is_none()
    );
}

#[test]
fn importable_primary_missing_its_catalog_binding_is_rejected() {
    let catalog = catalog();
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_authored_source("assets/textures/hero.png", "Texture2D")
        .unwrap();

    assert!(resolve_binding(&catalog, registry.lookup(id).unwrap()).is_err());
}
