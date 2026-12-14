#[test]
fn register_loader_and_load_from_bytes() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn load_from_bytes_emits_loaded_event() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    server.load_from_bytes::<TextAsset>(id, b"hello");

    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Loaded { id: eid, .. } if *eid == id));
}

#[test]
fn load_coalescing_same_id_returns_same_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let h1 = server.load_from_bytes::<TextAsset>(id, b"first");
    let h2 = server.load_from_bytes::<TextAsset>(id, b"second");

    assert_eq!(h1.id(), h2.id());
    assert_eq!(h1.get().unwrap().content, "first");
}

#[test]
fn load_same_id_as_other_type_fails_without_overwriting_canonical_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);

    let id = AssetId::new();
    let original = server.load_from_bytes::<TextAsset>(id, b"text");
    let wrong_type = server.load_from_bytes::<OtherAsset>(id, b"other");

    assert_eq!(original.state(), AssetState::Loaded);
    assert_eq!(original.get().unwrap().content, "text");
    assert_eq!(wrong_type.state(), AssetState::Failed);
    assert!(matches!(
        wrong_type.error().as_deref(),
        Some(AssetError::TypeMismatch {
            id: error_id,
            requested,
            ..
        }) if *error_id == id && requested == "OtherAsset"
    ));

    let canonical = server
        .get_handle::<TextAsset>(id)
        .expect("original typed handle should remain canonical");
    assert_eq!(canonical.get().unwrap().content, "text");
    assert!(server.get_handle::<OtherAsset>(id).is_none());

    let events = server.drain_events();
    assert_eq!(
        events
            .iter()
            .filter(
                |event| matches!(event, AssetEvent::Loaded { id: event_id, .. } if *event_id == id)
            )
            .count(),
        1
    );
    assert!(events
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)));
}

#[test]
fn type_mismatch_names_the_type_already_loaded_under_the_id() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);

    let id = AssetId::new();
    let _original = server.load_from_bytes::<TextAsset>(id, b"text");
    let expected = format!(
        "{} ({:?})",
        core::any::type_name::<TextAsset>(),
        AssetTypeId::of::<TextAsset>()
    );

    for wrong_type in [
        server.load::<OtherAsset>(id),
        server.load_from_bytes::<OtherAsset>(id, b"other"),
    ] {
        assert!(matches!(
            wrong_type.error().as_deref(),
            Some(AssetError::TypeMismatch { requested, actual, .. })
                if requested == "OtherAsset" && *actual == expected
        ));
    }
}

#[test]
fn load_rejects_catalog_type_mismatch_without_inserting_handle() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/asset.other"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load::<TextAsset>(id);

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::TypeMismatch {
            id: error_id,
            requested,
            actual,
        }) if *error_id == id && requested == "TextAsset" && actual == "OtherAsset"
    ));
    assert!(server.get_untyped_handle(id).is_none());
}

#[test]
fn has_catalog_entry_reports_catalog_membership_without_loading() {
    let id = AssetId::new();
    let missing = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/asset.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert!(server.has_catalog_entry(id));
    assert!(!server.has_catalog_entry(missing));
    assert!(server.get_untyped_handle(id).is_none());
}

#[test]
fn registered_type_names_include_runtime_catalog_keys() {
    assert_eq!(Image::TYPE_NAME, "Image");
}

#[test]
fn catalog_type_names_include_particle_effect_catalog_key() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "acacia.image.texture"
content_group = 1
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["project://assets/image.bin"]
"#,
    );
    let mut server = AssetServer::new();
    server.add_catalog(TomlCatalog::from_toml(&toml_str).unwrap());

    let handle = server.load::<Image>(id);

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::TypeMismatch {
            requested,
            actual,
            ..
        }) if requested == "Image" && actual == "acacia.image.texture"
    ));
}

#[test]
fn same_asset_type_loaders_are_selected_by_extension() {
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{a_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/first.a"]

[[entries]]
asset_id = "{b_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/second.b"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(a_id, b"one".to_vec());
    provider.insert(b_id, b"two".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let a = server.load::<TextAsset>(a_id);
    let b = server.load::<TextAsset>(b_id);

    let start = std::time::Instant::now();
    while a.state() != AssetState::Loaded || b.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("extension-selected loads timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(a.get().unwrap().content, "a:one");
    assert_eq!(b.get().unwrap().content, "b:two");
}

#[test]
fn same_asset_type_loader_rejects_unknown_catalog_extension() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/unknown.c"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"bad");

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
}

#[test]
fn catalog_type_selects_the_only_registered_loader_for_a_primary_asset() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/source.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn extensionless_imported_fragment_uses_the_only_registered_loader() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/source.png#sprite/idle_down"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn extensionless_imported_fragment_rejects_ambiguous_loaders() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/source.png#sprite/idle_down"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

    assert_eq!(handle.state(), AssetState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
}

#[test]
fn imported_fragment_uses_its_exact_registered_loader_suffix() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/source.png#sprite/idle_down.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn reload_uses_original_extension_loader_for_same_asset_type() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/sound.b"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "b:old");
    let _ = server.drain_events();

    server.perform_reload(id, b"new").unwrap();
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "b:new");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(events[0], AssetEvent::Reloaded { id: event_id } if event_id == id));
}

#[test]
fn reload_uses_current_catalog_extension_after_catalog_override() {
    let id = AssetId::new();
    let base_catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/asset.a"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/asset.b"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(base_catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.get().unwrap().content, "a:old");

    server.add_catalog(override_catalog);
    server.perform_reload(id, b"new").unwrap();
    assert_eq!(handle.get().unwrap().content, "b:new");
}

#[test]
fn reload_rejects_catalog_override_type_mismatch() {
    let id = AssetId::new();
    let base_catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "base.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/asset.txt"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 2
file = "override.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 2
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/asset.txt"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);
    server.add_catalog(base_catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.get().unwrap().content, "old");
    server.drain_events();

    server.add_catalog(override_catalog);
    let result = server.perform_reload(id, b"new");

    assert!(matches!(
        result,
        Err(AssetError::TypeMismatch {
            id: error_id,
            requested,
            actual,
        }) if error_id == id && requested == "TextAsset" && actual == "OtherAsset"
    ));
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    match &events[0] {
        AssetEvent::ReloadFailed { id: event_id, error } => {
            assert_eq!(*event_id, id);
            assert!(matches!(
                &**error,
                AssetError::TypeMismatch {
                    id: inner_id,
                    requested,
                    actual,
                } if *inner_id == id && requested == "TextAsset" && actual == "OtherAsset"
            ));
        }
        other => panic!("expected ReloadFailed event, got {other:?}"),
    }
}
