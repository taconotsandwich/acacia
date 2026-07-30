use std::path::PathBuf;

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1, AssetGroupV1};
use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId, TomlCatalog};
use acacia_loader::handle::HandleState;
use acacia_loader::server::{AssetEvent, AssetServer};
use acacia_loader::{
    BinaryAsset, BinaryAssetLoader, BinaryCatalog, DevelopmentCatalog, DevelopmentProvider,
    LocalProvider, TextAsset, TextAssetLoader,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const BINARY_BYTES: &[u8] = &[0, 1, 2, 3, 0xfe, 0xff];
const TEXT_BYTES: &[u8] = b"loader integration text";

fn temp_dir_unique(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "acacia-integ-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("failed to create temp dir");
    dir
}

fn wait_for_handle_loaded<T: acacia_core::Asset>(handle: &acacia_loader::Handle<T>) {
    let start = std::time::Instant::now();
    loop {
        let state = handle.state();
        if state == HandleState::Loaded {
            return;
        }
        if state == HandleState::Failed {
            panic!(
                "handle entered Failed state: {:?}",
                handle.error().map(|e| e.to_string())
            );
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("timed out waiting for handle to load (state: {:?})", state);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------------------
// Test 1: full_round_trip_pack_catalog_load
// ---------------------------------------------------------------------------

#[test]
fn full_round_trip_pack_catalog_load() {
    // 1. Create assets
    let binary_bytes = BINARY_BYTES.to_vec();
    let text_bytes = TEXT_BYTES.to_vec();

    // 2. Assign AssetIds
    let binary_id = AssetId::new();
    let text_id = AssetId::new();

    // 3. Pack both assets into the runtime's compact V1 content group.
    let encoded_group = encode_asset_group_v1(
        AssetGroupCompressionV1::None,
        &[
            (binary_id, binary_bytes.as_slice()),
            (text_id, text_bytes.as_slice()),
        ],
    )
    .expect("failed to encode group file");
    let group_data = encoded_group.into_bytes();

    // 4. Parse the group file to get its catalog-relative record offsets.
    let group_file = AssetGroupV1::from_bytes(&group_data).expect("failed to parse group file");
    let records = group_file.records();
    assert_eq!(records.len(), 2);

    assert_eq!(
        group_file.encoded_asset(binary_id),
        Some(binary_bytes.as_slice())
    );
    assert_eq!(
        group_file.encoded_asset(text_id),
        Some(text_bytes.as_slice())
    );
    // 5. Build catalog entries from the canonical V1 record metadata.
    let group_id = GroupId(1);

    let binary_record = records.iter().find(|r| r.asset_id == binary_id).unwrap();
    let text_record = records.iter().find(|r| r.asset_id == text_id).unwrap();
    let entries = vec![
        CatalogEntry {
            asset_id: binary_id,
            type_name: "BinaryAsset".to_string(),
            content_group: group_id,
            offset: binary_record.offset,
            compressed_size: binary_record.compressed_size,
            uncompressed_size: binary_bytes.len() as u32,
            dependencies: vec![],
            keys: vec!["project://assets/data/payload.bin".to_string()],
            labels: vec!["level_1".to_string()],
        },
        CatalogEntry {
            asset_id: text_id,
            type_name: "TextAsset".to_string(),
            content_group: group_id,
            offset: text_record.offset,
            compressed_size: text_record.compressed_size,
            uncompressed_size: text_bytes.len() as u32,
            dependencies: vec![],
            keys: vec!["project://assets/data/message.txt".to_string()],
            labels: vec!["level_1".to_string()],
        },
    ];

    let groups = vec![GroupDescriptor {
        id: group_id,
        file: "group_0.bin".to_string(),
        compression: Compression::None,
        always_loaded: false,
    }];

    // 6. Generate a BinaryCatalog and write it + the group file to disk
    let catalog_bytes = BinaryCatalog::encode(&entries, &groups);
    let catalog =
        BinaryCatalog::from_bytes(&catalog_bytes).expect("failed to parse binary catalog");

    let tmp = temp_dir_unique("round-trip");
    let group_path = tmp.join("group_0.bin");
    std::fs::write(&group_path, &group_data).expect("failed to write group file");

    // 7. Create an AssetServer with both loaders
    let mut server = AssetServer::new();
    server.register_loader(BinaryAssetLoader);
    server.register_loader(TextAssetLoader);

    // 8. Create a LocalProvider pointing at the tempdir
    let provider = LocalProvider::new(&tmp);

    // 9-10. Add catalog and provider to the server
    server.add_catalog(catalog);
    server.add_provider(provider);

    // 11. Load each asset by ID
    let binary_handle = server.load::<BinaryAsset>(binary_id);
    let text_handle = server.load::<TextAsset>(text_id);

    // 12. Wait for async completion
    wait_for_handle_loaded(&binary_handle);
    wait_for_handle_loaded(&text_handle);

    // 13. Verify the binary asset
    let loaded_binary = binary_handle.get().expect("binary asset should be loaded");
    assert_eq!(loaded_binary.bytes, binary_bytes);

    // 14. Verify the text asset
    let loaded_text = text_handle.get().expect("text asset should be loaded");
    assert_eq!(loaded_text.text.as_bytes(), text_bytes);

    // Verify events were emitted
    let events = server.drain_events();
    assert_eq!(events.len(), 2);
    let loaded_ids: Vec<AssetId> = events
        .iter()
        .filter_map(|e| match e {
            AssetEvent::Loaded { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(loaded_ids.contains(&binary_id));
    assert!(loaded_ids.contains(&text_id));

    // Also test loading by key
    let binary_by_key = server
        .load_key::<BinaryAsset>("project://assets/data/payload.bin")
        .expect("key lookup should succeed");
    assert_eq!(binary_by_key.id(), binary_id);
    assert_eq!(binary_by_key.state(), HandleState::Loaded);

    // Cleanup
    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// Test 2: development_catalog_provider_flow
// ---------------------------------------------------------------------------

#[test]
fn development_catalog_provider_flow() {
    let cache_dir = temp_dir_unique("editor-flow");

    // 1. Write raw asset bytes to individual files in the cache directory
    std::fs::write(cache_dir.join("payload.bin"), BINARY_BYTES)
        .expect("failed to write binary cache");
    std::fs::write(cache_dir.join("message.txt"), TEXT_BYTES).expect("failed to write text cache");

    // 2. Create an DevelopmentCatalog, register each asset
    let binary_id = AssetId::new();
    let text_id = AssetId::new();

    let mut development_catalog = DevelopmentCatalog::new();
    development_catalog.register(
        binary_id,
        "BinaryAsset",
        "payload.bin",
        Some("data/payload.bin"),
    );
    development_catalog.register(
        text_id,
        "TextAsset",
        "message.txt",
        Some("data/message.txt"),
    );

    // 3. Create an DevelopmentProvider pointing at the cache dir
    let development_provider = DevelopmentProvider::new(&cache_dir);

    // 4. Create an AssetServer with loaders, add the catalog and provider
    let mut server = AssetServer::new();
    server.register_loader(BinaryAssetLoader);
    server.register_loader(TextAssetLoader);
    server.add_catalog(development_catalog);
    server.add_provider(development_provider);

    // 5. Load assets by key
    let binary_handle = server
        .load_key::<BinaryAsset>("data/payload.bin")
        .expect("binary key should resolve");
    let text_handle = server
        .load_key::<TextAsset>("data/message.txt")
        .expect("text key should resolve");
    wait_for_handle_loaded(&binary_handle);
    wait_for_handle_loaded(&text_handle);

    // Verify binary asset
    let loaded_binary = binary_handle.get().expect("binary asset should be loaded");
    assert_eq!(loaded_binary.bytes, BINARY_BYTES);

    // Verify text asset
    let loaded_text = text_handle.get().expect("text asset should be loaded");
    assert_eq!(loaded_text.text.as_bytes(), TEXT_BYTES);

    // Cleanup
    let _ = std::fs::remove_dir_all(&cache_dir);
}

// ---------------------------------------------------------------------------
// Test 3: toml_and_binary_catalog_agree
// ---------------------------------------------------------------------------

#[test]
fn toml_and_binary_catalog_agree() {
    use acacia_loader::catalog::Catalog;

    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let id3 = AssetId::new();

    let entries = vec![
        CatalogEntry {
            asset_id: id1,
            type_name: "Mesh".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 1024,
            uncompressed_size: 2048,
            dependencies: vec![id2],
            keys: vec!["project://assets/meshes/hero.mesh".to_string()],
            labels: vec!["level_1".to_string(), "shared".to_string()],
        },
        CatalogEntry {
            asset_id: id2,
            type_name: "Image".to_string(),
            content_group: GroupId(1),
            offset: 1024,
            compressed_size: 512,
            uncompressed_size: 512,
            dependencies: vec![],
            keys: vec!["project://assets/textures/hero.png".to_string()],
            labels: vec!["level_1".to_string(), "level_2".to_string()],
        },
        CatalogEntry {
            asset_id: id3,
            type_name: "Material".to_string(),
            content_group: GroupId(2),
            offset: 0,
            compressed_size: 256,
            uncompressed_size: 256,
            dependencies: vec![],
            keys: vec!["project://assets/materials/basic.material".to_string()],
            labels: vec!["shared".to_string()],
        },
    ];

    let groups = vec![
        GroupDescriptor {
            id: GroupId(1),
            file: "group_0.bin".to_string(),
            compression: Compression::Lz4,
            always_loaded: false,
        },
        GroupDescriptor {
            id: GroupId(2),
            file: "group_1.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        },
    ];

    // Build BinaryCatalog via generate_catalog -> from_bytes
    let binary_bytes = acacia_loader::generate_catalog(&entries, &groups);
    let binary = BinaryCatalog::from_bytes(&binary_bytes).expect("binary catalog parse failed");

    // Build TomlCatalog from the same data by constructing TOML manually
    let toml_str = {
        let mut s = String::from("schema = 1\n\n");
        for g in &groups {
            let comp = match g.compression {
                Compression::None => "none",
                Compression::Lz4 => "lz4",
                Compression::Zstd => "zstd",
            };
            s.push_str(&format!(
                "[[groups]]\nid = {}\nfile = \"{}\"\ncompression = \"{}\"\n\n",
                g.id.0, g.file, comp
            ));
        }
        for e in &entries {
            s.push_str(&format!(
                "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
                e.asset_id,
                e.type_name,
                e.content_group.0,
                e.offset,
                e.compressed_size,
                e.uncompressed_size,
            ));
            if !e.dependencies.is_empty() {
                let deps: Vec<String> = e
                    .dependencies
                    .iter()
                    .map(|d| format!("\"{}\"", d))
                    .collect();
                s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
            }
            if !e.keys.is_empty() {
                let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{}\"", k)).collect();
                s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
            }
            if !e.labels.is_empty() {
                let ls: Vec<String> = e.labels.iter().map(|l| format!("\"{}\"", l)).collect();
                s.push_str(&format!("labels = [{}]\n", ls.join(", ")));
            }
            s.push('\n');
        }
        s
    };

    let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml catalog parse failed");

    // Verify resolve_id returns the same results
    for entry in &entries {
        let b = binary
            .resolve_id(entry.asset_id)
            .expect("binary: id not found");
        let t = toml_catalog
            .resolve_id(entry.asset_id)
            .expect("toml: id not found");
        assert_eq!(b.asset_id, t.asset_id);
        assert_eq!(b.type_name, t.type_name);
        assert_eq!(b.content_group, t.content_group);
        assert_eq!(b.offset, t.offset);
        assert_eq!(b.compressed_size, t.compressed_size);
        assert_eq!(b.uncompressed_size, t.uncompressed_size);
        assert_eq!(b.dependencies, t.dependencies);
        assert_eq!(b.keys, t.keys);
        assert_eq!(b.labels, t.labels);
    }

    // Verify resolve_key returns the same results
    for key in &[
        "project://assets/meshes/hero.mesh",
        "project://assets/textures/hero.png",
        "project://assets/materials/basic.material",
    ] {
        let b = binary.resolve_key(key).expect("binary: key not found");
        let t = toml_catalog.resolve_key(key).expect("toml: key not found");
        assert_eq!(b.asset_id, t.asset_id);
        assert_eq!(b.type_name, t.type_name);
    }

    // Verify resolve_label returns the same results
    for label in &["level_1", "level_2", "shared"] {
        let b_entries = binary.resolve_label(label);
        let t_entries = toml_catalog.resolve_label(label);
        assert_eq!(
            b_entries.len(),
            t_entries.len(),
            "label '{}' count mismatch",
            label
        );

        let mut b_ids: Vec<AssetId> = b_entries.iter().map(|e| e.asset_id).collect();
        let mut t_ids: Vec<AssetId> = t_entries.iter().map(|e| e.asset_id).collect();
        b_ids.sort_by_key(|id| id.uuid());
        t_ids.sort_by_key(|id| id.uuid());
        assert_eq!(b_ids, t_ids, "label '{}' ids mismatch", label);
    }

    // Verify group_descriptor returns the same results
    for group in &groups {
        let b = binary
            .group_descriptor(group.id)
            .expect("binary: group not found");
        let t = toml_catalog
            .group_descriptor(group.id)
            .expect("toml: group not found");
        assert_eq!(b.id, t.id);
        assert_eq!(b.file, t.file);
        assert_eq!(b.compression, t.compression);
    }

    // Verify missing lookups agree
    let missing_id = AssetId::new();
    assert!(binary.resolve_id(missing_id).is_none());
    assert!(toml_catalog.resolve_id(missing_id).is_none());

    assert!(binary.resolve_key("nonexistent").is_none());
    assert!(toml_catalog.resolve_key("nonexistent").is_none());

    assert!(binary.resolve_label("nonexistent").is_empty());
    assert!(toml_catalog.resolve_label("nonexistent").is_empty());

    assert!(binary.group_descriptor(GroupId(999)).is_none());
    assert!(toml_catalog.group_descriptor(GroupId(999)).is_none());
}

// ---------------------------------------------------------------------------
// Test 4: app_integration_with_all_plugins
// ---------------------------------------------------------------------------

#[test]
fn app_integration_with_all_plugins() {
    use acacia_app::App;
    use acacia_loader::AssetLoaderPlugin;

    // 1. Create an App
    let mut app = App::new();

    // 2. Add AssetLoaderPlugin
    app.add_plugin(AssetLoaderPlugin);

    // 3. Register the runtime asset loaders on the AssetServer resource
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(BinaryAssetLoader);
        server.register_loader(TextAssetLoader);
    }

    // 4. Load a binary asset from bytes via load_from_bytes
    let binary_id = AssetId::new();

    let handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<BinaryAsset>(binary_id, BINARY_BYTES)
    };

    // 5. Verify the handle is Loaded immediately (sync path)
    assert_eq!(handle.state(), HandleState::Loaded);
    let loaded_binary = handle.get().expect("binary asset should be loaded");
    assert_eq!(loaded_binary.bytes, BINARY_BYTES);

    // 6. Run app.update() twice to process events through the command pipeline
    app.update();
    app.update();

    // 7. Verify AssetEvent::Loaded was emitted via the ECS event system
    let events = app.world.read_events::<AssetEvent>().unwrap();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Loaded { id, .. } if *id == binary_id));

    // Also test text loading through the App pipeline
    let text_id = AssetId::new();
    let text_catalog = TomlCatalog::from_toml(&format!(
        "schema = 1\n\n\
         [[entries]]\n\
         asset_id = \"{text_id}\"\n\
         type_name = \"TextAsset\"\n\
         content_group = 1\n\
         offset = 0\n\
         compressed_size = {}\n\
         uncompressed_size = {}\n\
         keys = [\"project://assets/message.txt\"]\n",
        TEXT_BYTES.len(),
        TEXT_BYTES.len()
    ))
    .unwrap();
    app.world
        .resource_mut::<AssetServer>()
        .add_catalog(text_catalog);
    let text_handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<TextAsset>(text_id, TEXT_BYTES)
    };
    assert_eq!(text_handle.state(), HandleState::Loaded);
    assert_eq!(text_handle.get().unwrap().text.as_bytes(), TEXT_BYTES);

    // Two more updates to flush the text event
    app.update();
    app.update();

    let events = app.world.read_events::<AssetEvent>().unwrap();
    assert_eq!(events.len(), 1);
    let loaded_ids: Vec<AssetId> = events
        .iter()
        .filter_map(|e| match e {
            AssetEvent::Loaded { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(loaded_ids.contains(&text_id));
}
