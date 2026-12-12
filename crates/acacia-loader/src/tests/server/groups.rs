// -----------------------------------------------------------------------
// GroupHandle / load_label / load_group / preload tests
// -----------------------------------------------------------------------

#[test]
fn load_label_returns_group_handle() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/a.txt"]
labels = ["level_1"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/b.txt"]
labels = ["level_1"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id1, b"hello".to_vec());
    provider.insert(id2, b"world".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let group = server.load_label("level_1");
    assert_eq!(group.total_count(), 2);

    let ids = group.asset_ids();
    assert!(ids.contains(&id1));
    assert!(ids.contains(&id2));
}

#[test]
fn load_label_includes_failed_handle_when_dependency_start_errors() {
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
type_name = "UnknownAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/bad.unknown"]
labels = ["bad_label"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let group = server.load_label("bad_label");

    assert_eq!(group.total_count(), 1);
    assert_eq!(group.asset_ids(), vec![id]);
    assert_eq!(group.failed_count(), 1);
    assert!(group.has_failed());
    assert!(server.get_untyped_handle(id).is_none());
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)));
}

#[test]
fn load_group_includes_failed_handle_when_dependency_start_errors() {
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
type_name = "UnknownAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/bad.unknown"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let group = server.load_group(GroupId(1));

    assert_eq!(group.total_count(), 1);
    assert_eq!(group.asset_ids(), vec![id]);
    assert_eq!(group.failed_count(), 1);
    assert!(group.has_failed());
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)));
}

#[test]
fn load_label_reports_failed_existing_handle_type_mismatch() {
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
keys = ["project://assets/asset.other"]
labels = ["stale_label"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);
    server.add_catalog(base_catalog);

    let original = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(original.get().unwrap().content, "old");
    server.drain_events();

    server.add_catalog(override_catalog);
    let group = server.load_label("stale_label");

    assert_eq!(group.total_count(), 1);
    assert_eq!(group.asset_ids(), vec![id]);
    assert_eq!(group.failed_count(), 1);
    assert!(group.has_failed());
    assert_eq!(original.state(), AssetState::Loaded);
    assert_eq!(original.get().unwrap().content, "old");
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)));
}

#[test]
fn load_group_reports_failed_existing_handle_type_mismatch() {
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
keys = ["project://assets/asset.other"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);
    server.add_catalog(base_catalog);

    let original = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(original.get().unwrap().content, "old");
    server.drain_events();

    server.add_catalog(override_catalog);
    let group = server.load_group(GroupId(2));

    assert_eq!(group.total_count(), 1);
    assert_eq!(group.asset_ids(), vec![id]);
    assert_eq!(group.failed_count(), 1);
    assert!(group.has_failed());
    assert_eq!(original.state(), AssetState::Loaded);
    assert_eq!(original.get().unwrap().content, "old");
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id: event_id, .. } if *event_id == id)));
}

#[test]
fn load_by_key_untyped_rejects_existing_handle_type_mismatch() {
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
keys = ["project://assets/asset.other"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);
    server.add_catalog(base_catalog);

    let original = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(original.state(), AssetState::Loaded);

    server.add_catalog(override_catalog);
    let err = server
        .load_by_key_untyped("project://assets/asset.other")
        .expect_err("stale existing handle should not satisfy new catalog type");

    assert!(matches!(
        err,
        AssetError::TypeMismatch {
            id: error_id,
            requested,
            ..
        } if error_id == id && requested == "OtherAsset"
    ));
    assert_eq!(original.state(), AssetState::Loaded);
    assert_eq!(original.get().unwrap().content, "old");
}

#[test]
fn load_by_id_untyped_loads_from_catalog() {
    let id = AssetId::new();
    let catalog = TomlCatalog::from_toml(&format!(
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
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/asset.txt"]
"#,
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let untyped = server.load_by_id_untyped(id).unwrap();

    let start = std::time::Instant::now();
    while untyped.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("untyped asset load timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    let typed = untyped
        .typed::<TextAsset>()
        .expect("handle type should match");
    assert_eq!(typed.get().unwrap().content, "hello");
}

#[test]
fn load_label_empty_returns_empty_group() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let group = server.load_label("nonexistent_label");
    assert_eq!(group.total_count(), 0);
    assert!(group.is_complete());
}

#[test]
fn load_label_reuses_existing_handles() {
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
keys = ["project://assets/a.txt"]
labels = ["level_1"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let _pre_loaded = server.load::<TextAsset>(id);
    let group = server.load_label("level_1");
    assert_eq!(group.total_count(), 1);
}

#[test]
fn load_group_loads_by_group_id() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let id3 = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "g1.bin"
compression = "none"

[[groups]]
id = 2
file = "g2.bin"
compression = "none"

[[entries]]
asset_id = "{id1}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/a.txt"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/b.txt"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/c.txt"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id1, b"a".to_vec());
    provider.insert(id2, b"b".to_vec());
    provider.insert(id3, b"c".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let group = server.load_group(GroupId(1));
    assert_eq!(group.total_count(), 2);
    let ids = group.asset_ids();
    assert!(ids.contains(&id1));
    assert!(ids.contains(&id2));
    assert!(!ids.contains(&id3));
}

#[test]
fn preload_sets_critical_priority() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
schema = {FIXTURE_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "g.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/a.txt"]
labels = ["preload_me"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let group = server.preload("preload_me");
    assert_eq!(group.total_count(), 1);
    assert_eq!(server.priority(id), PriorityTier::Critical);
}

#[test]
fn preload_empty_label_no_panic() {
    let server = AssetServer::new();
    let group = server.preload("nonexistent");
    assert_eq!(group.total_count(), 0);
    assert!(group.is_complete());
}
