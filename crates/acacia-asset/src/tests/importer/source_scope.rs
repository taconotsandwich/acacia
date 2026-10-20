use super::*;

#[test]
fn catalog_preserves_extension_scopes_across_the_worker_wire() {
    let entry = catalog_entry("copy", "1", "acacia-core", &["txt", "css"])
        .with_editor_only_extensions(vec!["CSS".to_string()])
        .unwrap();
    let catalog = ImporterCatalog::new(vec![entry]).unwrap();
    let catalog: ImporterCatalog =
        serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    for path in [
        "assets/game.txt",
        "assets/Editor/palette.css",
        "assets/tools/eDiToR/palette.CSS",
    ] {
        assert!(
            catalog.default_binding_for_source(Path::new(path)).is_ok(),
            "{path}"
        );
    }
    for path in [
        "assets/game.css",
        "assets/editor.css",
        "assets/ui/editor.css",
    ] {
        assert!(
            catalog.default_binding_for_source(Path::new(path)).is_err(),
            "{path}"
        );
    }
    let entry = &catalog.importers()[0];
    assert!(entry.owns_source(Path::new("pkg://tools/editor/palette.css")));
    assert!(!entry.owns_source(Path::new("pkg://editor/palette.css")));
}

#[test]
fn scope_rejects_extensions_the_importer_does_not_own() {
    let entry = catalog_entry("copy", "1", "acacia-core", &["txt"]);
    assert!(matches!(
        entry.with_editor_only_extensions(vec!["html".to_string()]),
        Err(ImporterCatalogError::InvalidEditorOnlyExtension { .. })
    ));
}

#[test]
fn registry_binding_validation_respects_source_scope() {
    let entry = catalog_entry("document", "1", "acacia-ui", &["html"]);
    let unrestricted = ImporterCatalog::new(vec![entry.clone()]).unwrap();
    let scoped = ImporterCatalog::new(vec![entry
        .with_editor_only_extensions(vec!["html".to_string()])
        .unwrap()])
    .unwrap();
    let mut registry = AssetRegistry::new();
    unrestricted
        .register_imported_source(&mut registry, "assets/Editor/palette.html", "document")
        .unwrap();
    scoped.validate_registry(&registry).unwrap();
    unrestricted
        .register_imported_source(&mut registry, "assets/game.html", "document")
        .unwrap();
    assert!(scoped.validate_registry(&registry).is_err());
}
