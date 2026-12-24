#[test]
fn load_from_bytes_no_loader_fails() {
    let server = AssetServer::new();
    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), AssetState::Failed);
}

#[test]
fn async_load_completes() {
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
keys = ["project://assets/test.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"async".to_vec());

    let mut server = AssetServer::new();
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    server.connect_frame_demand(demand.clone());
    let _ = demand.take_work();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(id);

    // Wait for async completion (poll with timeout)
    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("async load timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "async");
    assert_eq!(
        demand.take_work(),
        acacia_app::FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}

#[test]
fn async_load_failure() {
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
keys = ["project://assets/missing.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    // No data in MemoryProvider -> will fail
    let provider = MemoryProvider::new();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(id);

    let start = std::time::Instant::now();
    while handle.state() == AssetState::Loading {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("async load timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), AssetState::Failed);
}

#[test]
fn async_coalescing() {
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
compressed_size = 4
uncompressed_size = 4
keys = ["project://assets/coalesced.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"data".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let h1 = server.load::<TextAsset>(id);
    let h2 = server.load::<TextAsset>(id);
    assert_eq!(h1.id(), h2.id());
}

#[test]
fn drain_events_includes_async() {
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
compressed_size = 2
uncompressed_size = 2
keys = ["project://assets/events.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"ok".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(id);

    // Wait for completion
    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    let events = server.drain_events();
    assert!(!events.is_empty());
    assert!(events
        .iter()
        .any(|e| matches!(e, AssetEvent::Loaded { id: eid, .. } if *eid == id)));
}

#[test]
fn multiple_concurrent_loads() {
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
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/a.txt"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/b.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id1, b"a".to_vec());
    provider.insert(id2, b"b".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let h1 = server.load::<TextAsset>(id1);
    let h2 = server.load::<TextAsset>(id2);

    let start = std::time::Instant::now();
    loop {
        if h1.state() == AssetState::Loaded && h2.state() == AssetState::Loaded {
            break;
        }
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(h1.get().unwrap().content, "a");
    assert_eq!(h2.get().unwrap().content, "b");
}

#[test]
fn load_key_resolves_through_catalog() {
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
keys = ["project://assets/test.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server
        .load_key::<TextAsset>("project://assets/test.txt")
        .unwrap();

    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "hello");

    handle.set_missing();
    let retried = server.retry::<TextAsset>(id);
    let start = std::time::Instant::now();
    while retried.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("retry timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(retried.get().unwrap().content, "hello");
}

#[test]
fn load_key_accepts_exact_project_asset_key() {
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
keys = ["project://assets/ui/chrome/title-background.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server
        .load_key::<TextAsset>("project://assets/ui/chrome/title-background.png")
        .unwrap();

    let start = std::time::Instant::now();
    while handle.state() != AssetState::Loaded {
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn load_key_rejects_noncanonical_query_forms() {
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
keys = ["project://assets/ui/crosshair.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    for query in ["assets/ui/crosshair.png", "ui/crosshair.png"] {
        assert!(server.load_key::<TextAsset>(query).is_err());
    }
}
