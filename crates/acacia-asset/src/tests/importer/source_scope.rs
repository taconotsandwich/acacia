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
    let scoped = ImporterCatalog::new(vec![
        entry
            .with_editor_only_extensions(vec!["html".to_string()])
            .unwrap(),
    ])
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

#[test]
fn narrowing_a_scope_treats_retained_bindings_as_unbound_importers() {
    let entry = catalog_entry("document", "1", "acacia-ui", &["html"]);
    let unrestricted = ImporterCatalog::new(vec![entry.clone()]).unwrap();
    let scoped = ImporterCatalog::new(vec![
        entry
            .with_editor_only_extensions(vec!["html".to_string()])
            .unwrap(),
    ])
    .unwrap();
    let mut registry = registry_with_importer_binding(
        "assets/unknown.raw",
        "unavailable",
        ImporterSettings::empty(),
    );
    for path in ["assets/game.html", "assets/Editor/palette.html"] {
        unrestricted
            .register_imported_source(&mut registry, path, "document")
            .unwrap();
    }
    let game = registry.lookup_by_path("assets/game.html").unwrap().clone();
    let mut skipped = scoped
        .validate_registry_tolerating_unbound(&registry)
        .unwrap();
    skipped.sort();
    assert_eq!(skipped, ["assets/game.html", "assets/unknown.raw"]);
    assert!(scoped.is_registry_entry_unbound(&game).unwrap());
    assert_eq!(
        scoped.materialize_registry_defaults(&mut registry).unwrap(),
        0
    );
    assert_eq!(registry.lookup_by_path("assets/game.html"), Some(&game));
    assert!(
        registry
            .lookup_by_path("assets/Editor/palette.html")
            .is_some()
    );
    assert!(registry.lookup_by_path("assets/unknown.raw").is_some());
    assert!(scoped.validate_registry(&registry).is_err());
}

#[test]
fn scoped_out_bindings_defer_settings_validation_until_the_claim_returns() {
    let entry = catalog_entry("document", "1", "acacia-ui", &["html"]);
    let unrestricted = ImporterCatalog::new(vec![entry.clone()]).unwrap();
    let scoped = ImporterCatalog::new(vec![
        entry
            .with_editor_only_extensions(vec!["html".to_string()])
            .unwrap(),
    ])
    .unwrap();
    let settings =
        ImporterSettings::new([("unexpected", acacia_binary::Value::Boolean(true))]).unwrap();
    let registry = registry_with_importer_binding("assets/game.html", "document", settings);
    let game = registry.lookup_by_path("assets/game.html").unwrap().clone();
    assert_eq!(
        scoped
            .validate_registry_tolerating_unbound(&registry)
            .unwrap(),
        ["assets/game.html"]
    );
    assert!(
        scoped
            .validate_registry(&registry)
            .unwrap_err()
            .to_string()
            .contains("source is not importable")
    );
    assert!(
        unrestricted
            .validate_registry(&registry)
            .unwrap_err()
            .to_string()
            .contains("invalid settings")
    );
    assert_eq!(registry.lookup_by_path("assets/game.html"), Some(&game));
}

#[test]
fn an_inactive_scope_preserves_missing_importer_tolerance() {
    let entry = catalog_entry("document", "1", "acacia-ui", &["html"])
        .with_editor_only_extensions(vec!["html".to_string()])
        .unwrap();
    let scoped = ImporterCatalog::new(vec![entry]).unwrap();
    let registry = registry_with_importer_binding(
        "assets/game.html",
        "unavailable",
        ImporterSettings::empty(),
    );
    assert_eq!(
        scoped
            .validate_registry_tolerating_unbound(&registry)
            .unwrap(),
        ["assets/game.html"]
    );
    assert!(scoped.validate_registry(&registry).is_err());
}

#[test]
fn player_validation_excludes_only_editor_folder_bindings() {
    let catalog = ImporterCatalog::empty();
    for (path, excluded) in [
        ("assets/editor/palette.html", true),
        ("assets/tools/EdItOr/palette.css", true),
        ("assets/game.html", false),
        ("assets/editor.html", false),
    ] {
        let registry =
            registry_with_importer_binding(path, "ui-document", ImporterSettings::empty());
        for role in [crate::ImportRole::Client, crate::ImportRole::Server] {
            let target = ImportTarget::standard("linux", role).unwrap();
            assert_eq!(
                catalog
                    .validate_registry_for_target(&registry, &target, false)
                    .is_ok(),
                excluded,
                "{role:?}: {path}"
            );
        }
        assert!(
            catalog
                .validate_registry_for_target(&registry, &ImportTarget::editor(), false)
                .is_err()
        );
    }
}

#[test]
fn no_importer_owns_a_cargo_manifest() {
    let catalog =
        ImporterCatalog::new(vec![catalog_entry("copy", "1", "acacia-core", &["toml"])]).unwrap();
    for path in [
        "Cargo.toml",
        "assets/scripts/rust/Cargo.toml",
        "pkg://tools/Cargo.toml",
    ] {
        assert!(
            catalog.entry_for_source(Path::new(path)).is_none(),
            "{path}"
        );
        assert!(
            !catalog.importers()[0].owns_source(Path::new(path)),
            "{path}"
        );
        assert!(
            catalog.default_binding_for_source(Path::new(path)).is_err(),
            "{path}"
        );
    }
    assert!(
        catalog
            .entry_for_source(Path::new("assets/config/Cargo-settings.toml"))
            .is_some()
    );

    let manifest = "assets/scripts/rust/Cargo.toml";
    let mut unbound = AssetRegistry::new();
    unbound
        .register_authored_source(manifest, "acacia.loader.text")
        .unwrap();
    assert!(catalog.validate_registry(&unbound).is_ok());

    let bound = registry_with_importer_binding(manifest, "copy", ImporterSettings::empty());
    assert_eq!(
        catalog
            .validate_registry_tolerating_unbound(&bound)
            .unwrap(),
        [manifest]
    );
    assert!(
        catalog
            .validate_registry(&bound)
            .unwrap_err()
            .to_string()
            .contains("source is not importable")
    );
}

#[test]
fn no_importer_owns_a_file_inside_a_script_crate() {
    let crates = vec![AssetKey::project("assets/scripts/rust").unwrap()];
    let catalog = ImporterCatalog::new(vec![catalog_entry(
        "copy",
        "1",
        "acacia-core",
        &["json", "html"],
    )])
    .unwrap()
    .with_script_crates(crates.clone())
    .unwrap();
    let catalog: ImporterCatalog =
        serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    assert_eq!(catalog.script_crates(), crates);
    for path in [
        "scripts/rust/examples/editor_perf/baseline.json",
        "assets/scripts/rust/tests/editor/settings/Acme.html",
        "project://assets/scripts/rust/target/debug/build/output.json",
    ] {
        assert!(
            catalog.entry_for_source(Path::new(path)).is_none(),
            "{path}"
        );
        assert!(
            catalog.default_binding_for_source(Path::new(path)).is_err(),
            "{path}"
        );
    }
    for path in [
        "assets/scripts/rust.json",
        "assets/scripts/rustacean/settings.json",
        "assets/ui/main.html",
        "pkg://tools/scripts/rust/main.html",
    ] {
        assert!(
            catalog.entry_for_source(Path::new(path)).is_some(),
            "{path}"
        );
    }

    let fixture = "assets/scripts/rust/tests/editor/settings/Acme.html";
    let mut unbound = AssetRegistry::new();
    unbound
        .register_authored_source(fixture, "acacia.loader.text")
        .unwrap();
    assert!(catalog.validate_registry(&unbound).is_ok());

    let bound = registry_with_importer_binding(fixture, "copy", ImporterSettings::empty());
    assert_eq!(
        catalog
            .validate_registry_tolerating_unbound(&bound)
            .unwrap(),
        [fixture]
    );
    assert!(
        catalog
            .validate_registry(&bound)
            .unwrap_err()
            .to_string()
            .contains("source is not importable")
    );
}

#[test]
fn a_script_crate_lies_below_the_project_assets() {
    for key in [
        "project://assets",
        "project://scripts/rust",
        "project://assets/scripts/rust#lib",
        "pkg://tools/scripts/rust",
        "builtin://scripts/rust",
    ] {
        let key = AssetKey::parse(key).unwrap();
        assert!(
            matches!(
                ImporterCatalog::empty().with_script_crates(vec![key.clone()]),
                Err(ImporterCatalogError::InvalidScriptCrate { .. })
            ),
            "{key}"
        );
    }
    assert!(
        serde_json::from_str::<ImporterCatalog>(
            r#"{"importers":[],"script_crates":["pkg://tools/scripts/rust"]}"#
        )
        .is_err()
    );
}
