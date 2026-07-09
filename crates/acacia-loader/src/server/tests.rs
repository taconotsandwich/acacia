use super::*;
use crate::catalog::TomlCatalog;
use crate::handle::HandleState;
use crate::loader::LoadContext;
use crate::provider::MemoryProvider;

struct TextAsset {
    content: String,
}
impl acacia_core::Resource for TextAsset {}
impl Asset for TextAsset {}

struct OtherAsset;
impl acacia_core::Resource for OtherAsset {}
impl Asset for OtherAsset {}

struct Image;
impl acacia_core::Resource for Image {}
impl Asset for Image {}

struct TextLoader;
impl AssetLoader for TextLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset { content })
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

struct OtherLoader;
impl AssetLoader for OtherLoader {
    type Asset = OtherAsset;
    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<OtherAsset, AssetError> {
        Ok(OtherAsset)
    }
    fn extensions(&self) -> &[&str] {
        &["other"]
    }
}

struct ExtALoader;
impl AssetLoader for ExtALoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset {
            content: format!("a:{content}"),
        })
    }
    fn extensions(&self) -> &[&str] {
        &["a"]
    }
}

struct ExtBLoader;
impl AssetLoader for ExtBLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset {
            content: format!("b:{content}"),
        })
    }
    fn extensions(&self) -> &[&str] {
        &["b"]
    }
}

#[test]
fn register_loader_and_load_from_bytes() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), HandleState::Loaded);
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

    assert_eq!(original.state(), HandleState::Loaded);
    assert_eq!(original.get().unwrap().content, "text");
    assert_eq!(wrong_type.state(), HandleState::Failed);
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
fn load_rejects_catalog_type_mismatch_without_inserting_handle() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
[[entries]]
asset_id = "{id}"
type_name = "OtherAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["asset.other"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load::<TextAsset>(id);

    assert_eq!(handle.state(), HandleState::Failed);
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
[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["asset.txt"]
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
    let names = registered_type_names::<Image>();
    assert!(names.iter().any(|name| name == "Image"));
    assert!(names.iter().any(|name| name == "Texture"));
}

#[test]
fn catalog_type_names_include_particle_effect_catalog_key() {
    // Authored particle effects resolve via the namespaced type string the
    // importer writes into the `.acaciadata` envelope.
    assert_eq!(
        catalog_type_names_for_runtime_type("ParticleEffect"),
        &["acacia.particles.ParticleEffect"]
    );
}

#[test]
fn same_asset_type_loaders_are_selected_by_extension() {
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["first.a"]

[[entries]]
asset_id = "{b_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["second.b"]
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
    while a.state() != HandleState::Loaded || b.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("extension-selected loads timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(a.get().unwrap().content, "a:one");
    assert_eq!(b.get().unwrap().content, "b:two");
}

#[test]
fn same_asset_type_loader_rejects_unknown_catalog_extension() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["unknown.c"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"bad");

    assert_eq!(handle.state(), HandleState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
}

#[test]
fn duplicate_loader_registration_keeps_single_loader_extension_fallback() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["source.png#sprite/idle_down"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(TextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");

    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn reload_uses_original_extension_loader_for_same_asset_type() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["sound.b"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.get().unwrap().content, "b:old");

    server.perform_reload(id, b"new").unwrap();
    assert_eq!(handle.get().unwrap().content, "b:new");
}

#[test]
fn reload_uses_current_catalog_extension_after_catalog_override() {
    let id = AssetId::new();
    let base_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.a"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.b"]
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
keys = ["asset.txt"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.txt"]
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
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    let events = server.drain_events();
    assert!(events
        .iter()
        .all(|event| !matches!(event, AssetEvent::Reloaded { id: event_id } if *event_id == id)));
    assert!(events.iter().any(
        |event| matches!(event, AssetEvent::ReloadFailed { id: event_id, .. } if *event_id == id)
    ));
}

#[test]
fn load_from_bytes_no_loader_fails() {
    let server = AssetServer::new();
    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), HandleState::Failed);
}

#[test]
fn async_load_completes() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["test.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"async".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(id);

    // Wait for async completion (poll with timeout)
    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("async load timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "async");
}

#[test]
fn async_load_failure() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
    while handle.state() == HandleState::Loading {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("async load timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), HandleState::Failed);
}

#[test]
fn async_coalescing() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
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

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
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
        if h1.state() == HandleState::Loaded && h2.state() == HandleState::Loaded {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(h1.get().unwrap().content, "a");
    assert_eq!(h2.get().unwrap().content, "b");
}

#[test]
fn load_key_resolves_through_catalog() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["test.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(id, b"hello".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load_key::<TextAsset>("test.txt").unwrap();

    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn load_key_accepts_project_assets_uri_for_relative_catalog_key() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["ui/chrome/title-background.png"]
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
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "hello");
}

#[test]
fn load_key_resolves_all_forms_for_assets_prefixed_catalog_key() {
    // The catalog entry's stored key carries the canonical `assets/` prefix
    // (exactly what the registry writes). All three query forms must
    // resolve to it: verbatim, the canonical `project://assets/...` URI, and
    // the bare project-relative form.
    for query in [
        "assets/ui/crosshair.png",
        "project://assets/ui/crosshair.png",
        "ui/crosshair.png",
    ] {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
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
keys = ["assets/ui/crosshair.png"]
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
            .load_key::<TextAsset>(query)
            .unwrap_or_else(|err| panic!("query {query:?} failed to resolve: {err:?}"));

        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("query {query:?} timed out");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert_eq!(
            handle.get().unwrap().content,
            "hello",
            "query {query:?} resolved to the wrong entry"
        );
    }
}

#[test]
fn load_by_key_untyped_accepts_project_assets_uri_for_relative_catalog_key() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["ui/chrome/title-background.png"]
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
        .load_by_key_untyped("project://assets/ui/chrome/title-background.png")
        .unwrap();

    assert_eq!(handle.id(), id);
}

#[test]
fn load_missing_catalog_entry_fails() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let handle = server.load::<TextAsset>(AssetId::new());
    assert_eq!(handle.state(), HandleState::Failed);
}

#[test]
fn get_handle_returns_existing() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    server.load_from_bytes::<TextAsset>(id, b"hi");

    let handle = server.get_handle::<TextAsset>(id).expect("should exist");
    assert_eq!(handle.id(), id);
}

#[test]
fn get_handle_returns_none_for_unknown() {
    let server = AssetServer::new();
    assert!(server.get_handle::<TextAsset>(AssetId::new()).is_none());
}

#[test]
fn entry_ids_matching_filters_catalog_entries_without_entry_clones() {
    let text_id = AssetId::new();
    let image_id = AssetId::new();
    let override_id = AssetId::new();
    let catalog_a = TomlCatalog::from_toml(&format!(
        r#"
[[groups]]
id = 1
file = "group-a.bin"
compression = "none"

[[entries]]
asset_id = "{text_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["text/a.txt"]
labels = ["startup"]

[[entries]]
asset_id = "{image_id}"
type_name = "Image"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["image/a.png"]
labels = ["startup"]

[[entries]]
asset_id = "{override_id}"
type_name = "TextAsset"
content_group = 1
offset = 2
compressed_size = 1
uncompressed_size = 1
keys = ["text/old.txt"]
labels = ["startup"]
"#,
    ))
    .unwrap();
    let catalog_b = TomlCatalog::from_toml(&format!(
        r#"
[[groups]]
id = 2
file = "group-b.bin"
compression = "none"

[[entries]]
asset_id = "{override_id}"
type_name = "Image"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["image/override.png"]
labels = ["startup"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.add_catalog(catalog_a);
    server.add_catalog(catalog_b);

    let ids = server.entry_ids_matching(|entry| entry.type_name == "TextAsset");

    assert_eq!(ids, vec![text_id]);
}

#[test]
fn load_key_missing_key_returns_error() {
    let server = AssetServer::new();
    let result = server.load_key::<TextAsset>("nonexistent");
    assert!(result.is_err());
}

#[test]
fn failed_load_emits_failed_event() {
    let server = AssetServer::new();
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"data");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Failed { .. }));
}

#[test]
fn drain_events_clears_queue() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"a");
    server.load_from_bytes::<TextAsset>(AssetId::new(), b"b");

    let events = server.drain_events();
    assert_eq!(events.len(), 2);

    let events = server.drain_events();
    assert!(events.is_empty());
}

#[test]
fn drain_events_preserves_pending_queue_capacity() {
    let server = AssetServer::new();
    {
        let mut events = server.pending_events.lock().unwrap();
        events.reserve(8);
    }
    let capacity = server.pending_events.lock().unwrap().capacity();

    server.push_event_sync(AssetEvent::Removed { id: AssetId::new() });
    let events = server.drain_events();

    assert_eq!(events.len(), 1);
    let pending = server.pending_events.lock().unwrap();
    assert!(pending.is_empty());
    assert_eq!(pending.capacity(), capacity);
}

#[test]
fn drain_reload_requests_preserves_queue_capacity() {
    let server = AssetServer::new();
    {
        let mut reloads = server.reload_requests.lock().unwrap();
        reloads.reserve(8);
    }
    let capacity = server.reload_requests.lock().unwrap().capacity();

    server.request_reload(AssetId::new(), b"new".to_vec());
    let reloads = server.drain_reload_requests();

    assert_eq!(reloads.len(), 1);
    let pending = server.reload_requests.lock().unwrap();
    assert!(pending.is_empty());
    assert_eq!(pending.capacity(), capacity);
}

#[test]
fn pending_dependency_cycle_ids_finds_only_pending_cycles() {
    let a = AssetId::new();
    let b = AssetId::new();
    let c = AssetId::new();
    let outside = AssetId::new();

    let b_deps = [c];
    let c_deps = [b];
    let outside_deps = [a];
    let cycles = pending_dependency_cycle_ids([
        (a, &[][..]),
        (b, &b_deps[..]),
        (c, &c_deps[..]),
        (outside, &outside_deps[..]),
    ]);

    assert!(!cycles.contains(&a));
    assert!(cycles.contains(&b));
    assert!(cycles.contains(&c));
    assert!(!cycles.contains(&outside));
}

#[test]
fn pending_dependency_cycle_ids_ignores_non_pending_dependencies() {
    let a = AssetId::new();
    let external = AssetId::new();
    let deps = [external];

    let cycles = pending_dependency_cycle_ids([(a, &deps[..])]);

    assert!(cycles.is_empty());
}

#[test]
fn id_to_path_resolves_through_catalog() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["textures/hero.png"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(server.id_to_path(id), Some("textures/hero.png".to_string()));
}

#[test]
fn type_name_for_id_resolves_through_catalog() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["data/hero.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(server.type_name_for_id(id), Some("TextAsset".to_string()));
}

#[test]
fn id_to_path_returns_none_for_unknown() {
    let server = AssetServer::new();
    assert_eq!(server.id_to_path(AssetId::new()), None);
}

#[test]
fn catalog_dependency_queries_use_entry_metadata() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let toml_str = format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 6
uncompressed_size = 6
keys = ["parent.txt"]
dependencies = ["{child_id}", "{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.txt"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);

    assert_eq!(server.dependencies_of(parent_id), vec![child_id]);
    assert_eq!(server.dependents_of(child_id), vec![parent_id]);
}

// -----------------------------------------------------------------------
// Dependency loading tests
// -----------------------------------------------------------------------

/// A loader that records dependencies listed in the byte content.
/// Format: "content|dep_id1,dep_id2,..."
struct DepTextLoader;
impl AssetLoader for DepTextLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let s = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        if let Some((content, deps_str)) = s.split_once('|') {
            for dep in deps_str.split(',').filter(|s| !s.is_empty()) {
                let dep_id: AssetId = dep
                    .parse()
                    .map_err(|e| AssetError::Deserialize(format!("{e:?}")))?;
                ctx.add_dependency(dep_id);
            }
            Ok(TextAsset {
                content: content.to_string(),
            })
        } else {
            Ok(TextAsset { content: s })
        }
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

fn make_dep_catalog(entries: &[(AssetId, &str, &[AssetId])]) -> (String, MemoryProvider) {
    let mut toml =
        String::from("[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\n");
    let mut provider = MemoryProvider::new();
    for (id, content, deps) in entries {
        let deps_toml: Vec<String> = deps.iter().map(|d| format!("\"{d}\"")).collect();
        let dep_str: String = deps
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let data = if deps.is_empty() {
            content.to_string()
        } else {
            format!("{content}|{dep_str}")
        };
        let data_bytes = data.as_bytes();
        toml.push_str(&format!(
                "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"TextAsset\"\ncontent_group = 1\noffset = 0\ncompressed_size = {}\nuncompressed_size = {}\nkeys = [\"{id}.txt\"]\ndependencies = [{}]\n\n",
                data_bytes.len(),
                data_bytes.len(),
                deps_toml.join(", "),
            ));
        provider.insert(*id, data_bytes.to_vec());
    }
    (toml, provider)
}

#[test]
fn sync_load_from_bytes_with_dependency_waits_for_dependency() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let bytes = format!("parent|{child_id}");
    let handle = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

    assert_eq!(
        handle.state(),
        HandleState::Loading,
        "parent must stay Loading until its dependency is loaded"
    );

    let start = std::time::Instant::now();
    while handle.state() == HandleState::Loading {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for sync dependency resolution");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should have been auto-started");
    assert_eq!(child.state(), HandleState::Loaded);
    assert_eq!(child.get().unwrap().content, "child");
}

#[test]
fn reload_with_new_loader_dependency_completes_after_dependency_loads() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, b"old");
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");

    let bytes = format!("new|{child_id}");
    server.perform_reload(parent_id, bytes.as_bytes()).unwrap();
    assert_eq!(
        handle.get().unwrap().content,
        "old",
        "old asset should remain live until reload dependencies finish"
    );

    let start = std::time::Instant::now();
    while handle.get().unwrap().content != "new" {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for pending reload dependency resolution");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), HandleState::Loaded);
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Reloaded { id } if *id == parent_id)));
}

#[test]
fn dependency_with_unregistered_catalog_type_fails_parent() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let parent_bytes = format!("parent|{child_id}");
    let toml_str = format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.unknown"]
"#,
        parent_bytes.len(),
        parent_bytes.len(),
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

    assert_eq!(handle.state(), HandleState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
    assert!(server.get_untyped_handle(child_id).is_none());

    let events = server.drain_events();
    assert!(events
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
}

#[test]
fn dependency_with_unregistered_type_does_not_fall_back_to_extension() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let parent_bytes = format!("parent|{child_id}");
    let toml_str = format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["parent.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "UnknownDependencyAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["child.txt"]
"#,
        parent_bytes.len(),
        parent_bytes.len(),
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let handle = server.load_from_bytes::<TextAsset>(parent_id, parent_bytes.as_bytes());

    assert_eq!(handle.state(), HandleState::Failed);
    assert!(matches!(
        handle.error().as_deref(),
        Some(AssetError::NoLoader(_))
    ));
    assert!(server.get_untyped_handle(child_id).is_none());
}

#[test]
fn missing_dependency_fails_parent_instead_of_staying_pending() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, _provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);

    let child = server.load_from_bytes::<TextAsset>(child_id, b"child");
    assert_eq!(child.state(), HandleState::Loaded);
    server.mark_missing(child_id);
    server.drain_events();

    let bytes = format!("parent|{child_id}");
    let parent = server.load_from_bytes::<TextAsset>(parent_id, bytes.as_bytes());

    assert_eq!(parent.state(), HandleState::Failed);
    assert!(matches!(
        parent.error().as_deref(),
        Some(AssetError::NotFound(_))
    ));
    assert!(server
        .drain_events()
        .iter()
        .any(|event| matches!(event, AssetEvent::Failed { id, .. } if *id == parent_id)));
}

#[test]
fn dep_auto_load_simple() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let (toml_str, provider) =
        make_dep_catalog(&[(parent_id, "parent", &[child_id]), (child_id, "child", &[])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    // Parent stays Loading until deps resolve. Poll process_dependencies.
    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!(
                "timed out, parent={:?}, child={:?}",
                handle.state(),
                server.get_handle::<TextAsset>(child_id).map(|h| h.state())
            );
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should exist");
    assert_eq!(child.state(), HandleState::Loaded);
}

#[test]
fn catalog_dependencies_delay_parent_until_loaded() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();
    let toml_str = format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 6
uncompressed_size = 6
keys = ["project://assets/parent.txt"]
dependencies = ["{child_id}"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/child.txt#main"]
"#,
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(parent_id, b"parent".to_vec());
    provider.insert(child_id, b"child".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for catalog dependency");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.get().unwrap().content, "parent");
    let child = server
        .get_handle::<TextAsset>(child_id)
        .expect("child should be auto-loaded from catalog dependency");
    assert_eq!(child.get().unwrap().content, "child");
}

#[test]
fn dep_diamond() {
    //   A
    //  / \
    // B   C
    //  \ /
    //   D
    let a = AssetId::new();
    let b = AssetId::new();
    let c = AssetId::new();
    let d = AssetId::new();
    let (toml_str, provider) = make_dep_catalog(&[
        (a, "A", &[b, c]),
        (b, "B", &[d]),
        (c, "C", &[d]),
        (d, "D", &[]),
    ]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let ha = server.load::<TextAsset>(a);

    let start = std::time::Instant::now();
    while ha.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for diamond dep resolution");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(ha.get().unwrap().content, "A");
    assert_eq!(
        server
            .get_handle::<TextAsset>(d)
            .unwrap()
            .get()
            .unwrap()
            .content,
        "D"
    );
}

#[test]
fn dep_circular_detected_and_failed() {
    // A -> B -> A (circular)
    let a = AssetId::new();
    let b = AssetId::new();
    let (toml_str, provider) = make_dep_catalog(&[(a, "A", &[b]), (b, "B", &[a])]);

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let ha = server.load::<TextAsset>(a);

    // Both A and B depend on each other. Cycle detection should fail them.
    let start = std::time::Instant::now();
    while ha.state() == HandleState::Loading {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("circular dep caused hang");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(ha.state(), HandleState::Failed);
}

#[test]
fn dep_failure_cascades_to_parent() {
    let parent_id = AssetId::new();
    let child_id = AssetId::new();

    // Parent depends on child, but child has no data in provider -> fails.
    let toml_str = format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{parent_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = {}
uncompressed_size = {}
keys = ["{parent_id}.txt"]

[[entries]]
asset_id = "{child_id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["{child_id}.txt"]
"#,
        format!("parent|{child_id}").len(),
        format!("parent|{child_id}").len(),
    );

    let mut provider = MemoryProvider::new();
    provider.insert(parent_id, format!("parent|{child_id}").into_bytes());
    // child_id intentionally NOT inserted -> fetch will fail

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(parent_id);

    let start = std::time::Instant::now();
    while handle.state() == HandleState::Loading {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for failure cascade");
        }
        server.process_dependencies();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(handle.state(), HandleState::Failed);
}

#[test]
fn reload_with_new_dependency_fails_without_emitting_reloaded() {
    let mut server = AssetServer::new();
    server.register_loader(DepTextLoader);

    let id = AssetId::new();
    let dep_id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    server.drain_events();

    let reload_bytes = format!("new|{dep_id}");
    let result = server.perform_reload(id, reload_bytes.as_bytes());

    assert!(matches!(result, Err(AssetError::NotFound(_))));
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "old");
    let events = server.drain_events();
    assert!(events
        .iter()
        .all(|event| !matches!(event, AssetEvent::Reloaded { id: event_id } if *event_id == id)));
    assert!(events.iter().any(
        |event| matches!(event, AssetEvent::ReloadFailed { id: event_id, .. } if *event_id == id)
    ));
}

// -----------------------------------------------------------------------
// GroupHandle / load_label / load_group / preload tests
// -----------------------------------------------------------------------

#[test]
fn load_label_returns_group_handle() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["a.txt"]
labels = ["level_1"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 5
keys = ["b.txt"]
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
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = ""
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["bad.unknown"]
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
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = ""
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["bad.unknown"]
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
keys = ["asset.txt"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.other"]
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
    assert_eq!(original.state(), HandleState::Loaded);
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
keys = ["asset.txt"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.other"]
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
    assert_eq!(original.state(), HandleState::Loaded);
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
keys = ["asset.txt"]
"#,
    ))
    .unwrap();
    let override_catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.other"]
"#,
    ))
    .unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(OtherLoader);
    server.add_catalog(base_catalog);

    let original = server.load_from_bytes::<TextAsset>(id, b"old");
    assert_eq!(original.state(), HandleState::Loaded);

    server.add_catalog(override_catalog);
    let err = server
        .load_by_key_untyped("asset.other")
        .expect_err("stale existing handle should not satisfy new catalog type");

    assert!(matches!(
        err,
        AssetError::TypeMismatch {
            id: error_id,
            requested,
            ..
        } if error_id == id && requested == "OtherAsset"
    ));
    assert_eq!(original.state(), HandleState::Loaded);
    assert_eq!(original.get().unwrap().content, "old");
}

#[test]
fn load_by_id_untyped_loads_from_catalog() {
    let id = AssetId::new();
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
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
keys = ["asset.txt"]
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
    while untyped.state() != HandleState::Loaded {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("untyped asset load timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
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
keys = ["a.txt"]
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
keys = ["a.txt"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["b.txt"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 2
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["c.txt"]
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
keys = ["a.txt"]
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

// -----------------------------------------------------------------------
// unload_label tests
// -----------------------------------------------------------------------

#[test]
fn unload_label_removes_cached_handles() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["a.txt"]
labels = ["test_label"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["b.txt"]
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
            .map(|h| h.state() == HandleState::Loaded)
            .unwrap_or(false);
        let h2_loaded = server
            .get_handle::<TextAsset>(id2)
            .map(|h| h.state() == HandleState::Loaded)
            .unwrap_or(false);
        if h1_loaded && h2_loaded {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for assets to load");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    // Unload the label.
    let count = server.unload_label("test_label");
    assert_eq!(count, 2);

    // Handles should be removed from the server's map.
    assert!(server.get_handle::<TextAsset>(id1).is_none());
    assert!(server.get_handle::<TextAsset>(id2).is_none());
}

#[test]
fn unload_label_adds_loaded_to_eviction_pool() {
    let id = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["a.txt"]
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
            .map(|h| h.state() == HandleState::Loaded)
            .unwrap_or(false)
        {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for asset to load");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert_eq!(server.eviction_pool_bytes(), 0);

    server.unload_label("test_label");

    // Asset should now be in the eviction pool with its uncompressed_size.
    assert_eq!(server.eviction_pool_bytes(), 256);
}

#[test]
fn unload_label_does_not_affect_other_labels() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let toml_str = format!(
        r#"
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
keys = ["a.txt"]
labels = ["label_a"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 200
keys = ["b.txt"]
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
            .map(|h| h.state() == HandleState::Loaded)
            .unwrap_or(false);
        let h2_loaded = server
            .get_handle::<TextAsset>(id2)
            .map(|h| h.state() == HandleState::Loaded)
            .unwrap_or(false);
        if h1_loaded && h2_loaded {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(5) {
            panic!("timed out waiting for assets to load");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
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
keys = ["a.txt"]
labels = ["test_label"]
"#
    );

    let catalog = TomlCatalog::from_toml(&toml_str).unwrap();
    // No data in provider -- the load will fail eventually, but right
    // after calling load_label the handle will be in Loading state.
    let provider = MemoryProvider::new();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let _group = server.load_label("test_label");

    // Immediately try to unload -- asset should still be Loading.
    let count = server.unload_label("test_label");
    assert_eq!(count, 0, "in-flight load should not be unloaded");

    // Handle should still be in the server's map.
    assert!(server.get_untyped_handle(id).is_some());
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
keys = ["a.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id2}"
type_name = "TextAsset"
content_group = 1
offset = 5
compressed_size = 5
uncompressed_size = 75
keys = ["b.txt"]
labels = ["batch"]

[[entries]]
asset_id = "{id3}"
type_name = "TextAsset"
content_group = 1
offset = 10
compressed_size = 5
uncompressed_size = 100
keys = ["c.txt"]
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
        HandleState::Loaded
    );
    assert_eq!(
        server.get_handle::<TextAsset>(id2).unwrap().state(),
        HandleState::Loaded
    );
    assert_eq!(
        server.get_handle::<TextAsset>(id3).unwrap().state(),
        HandleState::Loaded
    );

    // Unload "batch" label.
    let count = server.unload_label("batch");
    assert_eq!(count, 2);

    // "batch" assets removed, "other" still present.
    assert!(server.get_handle::<TextAsset>(id1).is_none());
    assert!(server.get_handle::<TextAsset>(id2).is_none());
    assert!(server.get_handle::<TextAsset>(id3).is_some());

    // Eviction pool should contain both batch assets.
    assert_eq!(server.eviction_pool_bytes(), 50 + 75);
}

#[test]
fn mark_missing_transitions_loaded_handle() {
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server.load_from_bytes::<TextAsset>(id, b"hello");
    assert_eq!(handle.state(), HandleState::Loaded);

    server.mark_missing(id);
    assert_eq!(handle.state(), HandleState::Missing);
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

#[test]
fn load_uri_resolves_and_loads() {
    let project_dir = std::env::temp_dir().join(format!("acacia-uri-test-{}", std::process::id()));
    let assets_dir = project_dir.join("Assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("test.txt"), b"uri content").unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);

    let id = AssetId::new();
    let handle = server
        .load_uri::<TextAsset>(id, &project_dir, "assets://test.txt")
        .expect("load_uri should succeed");

    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(handle.get().unwrap().content, "uri content");

    let _ = std::fs::remove_dir_all(&project_dir);
}

#[test]
fn load_uri_invalid_scheme_fails() {
    let server = AssetServer::new();
    let id = AssetId::new();
    let result = server.load_uri::<TextAsset>(id, std::path::Path::new("/proj"), "file://test.txt");
    assert!(result.is_err());
}
