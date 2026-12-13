// -----------------------------------------------------------------------
// unload_label tests
// -----------------------------------------------------------------------

#[test]
fn unload_label_removes_cached_handles() {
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
uncompressed_size = 100
keys = ["project://assets/a.txt"]
labels = ["test_label"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["project://assets/b.txt"]
labels = ["test_label"]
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

    // Load assets via label.
    let _group = server.load_label("test_label");

    // Wait for both to load.
    let start = std::time::Instant::now();
    loop {
        let h1_loaded = server
            .get_handle::<TextAsset>(id1)
            .map(|h| h.state() == AssetState::Loaded)
            .unwrap_or(false);
        let h2_loaded = server
            .get_handle::<TextAsset>(id2)
            .map(|h| h.state() == AssetState::Loaded)
            .unwrap_or(false);
        if h1_loaded && h2_loaded {
            break;
        }
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for assets to load");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    // Unload the label.
    let count = server.unload_label("test_label");
    assert_eq!(count, 2);

    // Handles should be removed from the server's map.
    assert!(server.get_handle::<TextAsset>(id1).is_none());
    assert!(server.get_handle::<TextAsset>(id2).is_none());
}

#[test]
fn unload_label_keeps_external_readers_without_phantom_cache_entries() {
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
uncompressed_size = 256
keys = ["project://assets/a.txt"]
labels = ["test_label"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let _group = server.load_label("test_label");

    // Wait for the asset to load.
    let start = std::time::Instant::now();
    loop {
        if server
            .get_handle::<TextAsset>(id)
            .map(|h| h.state() == AssetState::Loaded)
            .unwrap_or(false)
        {
            break;
        }
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for asset to load");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    assert_eq!(server.eviction_pool_bytes(), 0);

    server.unload_label("test_label");

    assert_eq!(server.eviction_pool_bytes(), 0);
    assert_eq!(
        server.resident_memory().retained_revisions.estimated_bytes,
        5
    );
}

#[test]
fn unload_label_does_not_affect_other_labels() {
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
uncompressed_size = 100
keys = ["project://assets/a.txt"]
labels = ["label_a"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["project://assets/b.txt"]
labels = ["label_b"]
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

    let _g1 = server.load_label("label_a");
    let _g2 = server.load_label("label_b");

    // Wait for both to load.
    let start = std::time::Instant::now();
    loop {
        let h1_loaded = server
            .get_handle::<TextAsset>(id1)
            .map(|h| h.state() == AssetState::Loaded)
            .unwrap_or(false);
        let h2_loaded = server
            .get_handle::<TextAsset>(id2)
            .map(|h| h.state() == AssetState::Loaded)
            .unwrap_or(false);
        if h1_loaded && h2_loaded {
            break;
        }
        if start.elapsed() > core::time::Duration::from_secs(5) {
            panic!("timed out waiting for assets to load");
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }

    // Unload only label_a.
    let count = server.unload_label("label_a");
    assert_eq!(count, 1);

    // label_a asset should be gone from handles.
    assert!(server.get_handle::<TextAsset>(id1).is_none());
    // label_b asset should still be present.
    assert!(server.get_handle::<TextAsset>(id2).is_some());
}

#[test]
fn unload_label_skips_in_flight_loads() {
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
uncompressed_size = 100
keys = ["project://assets/a.txt"]
labels = ["test_label"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    // The provider holds the asset, so the load is in flight right after
    // load_label returns.
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let _group = server.load_label("test_label");

    // Immediately try to unload. The async path is still Loading, while the
    // synchronous path has already completed the fetch.
    let count = server.unload_label("test_label");

    #[cfg(feature = "async-loading")]
    {
    assert_eq!(count, 0, "in-flight load should not be unloaded");

    // Handle should still be in the server's map.
    assert!(server.get_untyped_handle(id).is_some());
    }

    #[cfg(not(feature = "async-loading"))]
    {
        assert_eq!(count, 1, "a completed synchronous load should be unloadable");
        assert!(server.get_untyped_handle(id).is_none());
    }
}

#[test]
fn unload_label_nonexistent_returns_zero() {
    let server = AssetServer::new();
    let count = server.unload_label("nonexistent");
    assert_eq!(count, 0);
}

#[test]
fn unload_label_sync_loaded_assets() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let id3 = AssetId::new();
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
uncompressed_size = 50
keys = ["project://assets/a.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 75
keys = ["project://assets/b.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 1
offset = 10
compressed_size = 5
uncompressed_size = 100
keys = ["project://assets/c.txt"]
labels = ["other"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    // Load synchronously via load_from_bytes so no async needed.
    server.load_from_bytes::<TextAsset>(id1, b"hello");
    server.load_from_bytes::<TextAsset>(id2, b"world");
    server.load_from_bytes::<TextAsset>(id3, b"other");

    // All three should be loaded.
    assert_eq!(
        server.get_handle::<TextAsset>(id1).unwrap().state(),
        AssetState::Loaded
    );
    assert_eq!(
        server.get_handle::<TextAsset>(id2).unwrap().state(),
        AssetState::Loaded
    );
    assert_eq!(
        server.get_handle::<TextAsset>(id3).unwrap().state(),
        AssetState::Loaded
    );

    // Unload "batch" label.
    let count = server.unload_label("batch");
    assert_eq!(count, 2);

    // "batch" assets removed, "other" still present.
    assert!(server.get_handle::<TextAsset>(id1).is_none());
    assert!(server.get_handle::<TextAsset>(id2).is_none());
    assert!(server.get_handle::<TextAsset>(id3).is_some());

    assert_eq!(server.eviction_pool_bytes(), 0);
    assert_eq!(server.resident_memory().total_bytes(), 5);
}

#[test]
fn mark_missing_transitions_loaded_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), AssetState::Loaded);

    server.mark_missing(id);
    assert_eq!(handle.state(), AssetState::Missing);
    assert!(
        handle.get().is_none(),
        "data should be cleared after mark_missing"
    );

    let events = server.drain_events();
    let has_removed = events
        .iter()
        .any(|e| matches!(e, AssetEvent::Removed { id: eid } if *eid == id));
    assert!(has_removed, "should emit Removed event");
}

#[test]
fn mark_missing_untracked_asset_is_noop() {
    let server = AssetServer::new();
    let id = AssetId::new();
    // Should not panic.
    server.mark_missing(id);
    assert!(server.drain_events().is_empty());
}

#[cfg(feature = "development")]
#[test]
fn load_uri_resolves_and_loads() {
    let project_dir = std::env::temp_dir().join(format!("acacia-uri-test-{}", std::process::id()));
    let assets_dir = project_dir.join("assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("test.txt"), b"uri content").unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server
        .load_uri::<TextAsset>(id, &project_dir, "project://assets/test.txt")
        .expect("load_uri should succeed");

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "uri content");

    let _ = std::fs::remove_dir_all(&project_dir);
}

#[cfg(feature = "development")]
#[test]
fn load_uri_invalid_scheme_fails() {
    let server = AssetServer::new();
    let id = AssetId::new();
    let result = server.load_uri::<TextAsset>(id, std::path::Path::new("/proj"), "file://test.txt");
    assert!(result.is_err());
}

#[test]
fn run_eviction_skips_candidate_changed_during_eviction_pass() {
    struct DropActionAsset(std::sync::Mutex<Option<alloc::boxed::Box<dyn FnOnce() + Send + Sync>>>);
    impl acacia_core::Resource for DropActionAsset {}
    impl Asset for DropActionAsset {
        const TYPE_NAME: &'static str = "DropActionAsset";
    }
    impl Drop for DropActionAsset {
        fn drop(&mut self) {
            if let Some(action) = self.0.lock().unwrap().take() {
                action();
            }
        }
    }

    struct DropActionLoader(std::sync::Mutex<Option<alloc::boxed::Box<dyn FnOnce() + Send + Sync>>>);
    impl AssetLoader for DropActionLoader {
        type Asset = DropActionAsset;
        fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<DropActionAsset, AssetError> {
            Ok(DropActionAsset(std::sync::Mutex::new(self.0.lock().unwrap().take())))
        }
        fn extensions(&self) -> &[&str] {
            &["drop"]
        }
    }

    // 1. State transitions away from Loaded (to Missing) after update_eviction_pool.
    {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        let target_id = AssetId::new();
        let target_handle = server.load_from_bytes::<TextAsset>(target_id, b"payload");
        let target_untyped = server.get_untyped_handle(target_id).unwrap();
        drop(target_handle);

        server.register_loader(DropActionLoader(std::sync::Mutex::new(Some(alloc::boxed::Box::new(
            move || target_untyped.erased_set_missing(),
        )))));
        let trigger_id = AssetId::new();
        drop(server.load_from_bytes::<DropActionAsset>(trigger_id, b"trigger"));
        server.set_priority(trigger_id, PriorityTier::Low);

        let evicted = server.run_eviction(0);
        assert_eq!(evicted, vec![trigger_id]);
        let retained = server
            .get_untyped_handle(target_id)
            .expect("missing handle must not be evicted as Loaded");
        assert_eq!(retained.state(), AssetState::Missing);
    }

    // 2. A payload reader Arc<T> is acquired after update_eviction_pool while ref_count stays 0.
    {
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        let target_id = AssetId::new();
        let target_handle = server.load_from_bytes::<TextAsset>(target_id, b"payload");
        let target_untyped = server.get_untyped_handle(target_id).unwrap();
        drop(target_handle);

        let held_reader: Arc<std::sync::Mutex<Option<Arc<TextAsset>>>> =
            Arc::new(std::sync::Mutex::new(None));
        let held_reader_clone = Arc::clone(&held_reader);
        server.register_loader(DropActionLoader(std::sync::Mutex::new(Some(alloc::boxed::Box::new(
            move || {
                let typed = target_untyped.typed::<TextAsset>().unwrap();
                *held_reader_clone.lock().unwrap() = typed.get();
            },
        )))));
        let trigger_id = AssetId::new();
        drop(server.load_from_bytes::<DropActionAsset>(trigger_id, b"trigger"));
        server.set_priority(trigger_id, PriorityTier::Low);

        let evicted = server.run_eviction(0);
        assert_eq!(evicted, vec![trigger_id]);
        let retained = server
            .get_handle::<TextAsset>(target_id)
            .expect("handle with an active payload reader must not be evicted");
        assert_eq!(retained.get().unwrap().content, "payload");
    }
}
