use std::collections::HashSet;

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::server::{AssetEvent, AssetServer};
use acacia_loader::{
    AssetError, AssetLoader, BinaryCatalog, Catalog, CatalogEntry, ComposableCatalog, Compression,
    GroupDescriptor, GroupId, Handle, HandleState, LoadContext, MemoryProvider, TomlCatalog,
};

// ---------------------------------------------------------------------------
// Test asset + loader
// ---------------------------------------------------------------------------

struct TextAsset {
    content: String,
}
impl Resource for TextAsset {}
impl Asset for TextAsset {}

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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_entry(
    id: AssetId,
    type_name: &str,
    group: GroupId,
    keys: Vec<&str>,
    labels: Vec<&str>,
    deps: Vec<AssetId>,
) -> CatalogEntry {
    CatalogEntry {
        asset_id: id,
        type_name: type_name.to_string(),
        content_group: group,
        offset: 0,
        compressed_size: 64,
        uncompressed_size: 64,
        dependencies: deps,
        keys: keys.into_iter().map(|s| s.to_string()).collect(),
        labels: labels.into_iter().map(|s| s.to_string()).collect(),
    }
}

fn make_group(id: u32) -> GroupDescriptor {
    GroupDescriptor {
        id: GroupId(id),
        file: format!("group_{id}.bin"),
        compression: Compression::None,
        always_loaded: false,
    }
}

fn entries_to_toml(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> String {
    let mut s = String::new();
    for g in groups {
        let comp = match g.compression {
            Compression::None => "none",
            Compression::Lz4 => "lz4",
            Compression::Zstd => "zstd",
        };
        s.push_str(&format!(
            "[[groups]]\nid = {}\nfile = \"{}\"\ncompression = \"{}\"\n\n",
            g.id.0, g.file, comp,
        ));
    }
    for e in entries {
        s.push_str(&format!(
            "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
            e.asset_id, e.type_name, e.content_group.0, e.offset, e.compressed_size, e.uncompressed_size,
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
}

fn wait_for_handle_loaded<T: Asset>(handle: &Handle<T>) {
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

/// Validate that a DLC catalog does not change the type_name of any asset
/// already present in the base catalog. Returns a list of (AssetId, base_type, dlc_type)
/// for any mismatches found.
fn validate_type_consistency(
    base: &dyn Catalog,
    dlc: &dyn Catalog,
) -> Vec<(AssetId, String, String)> {
    let mut mismatches = Vec::new();
    for dlc_entry in dlc.all_entries() {
        if let Some(base_entry) = base.resolve_id(dlc_entry.asset_id) {
            if base_entry.type_name != dlc_entry.type_name {
                mismatches.push((
                    dlc_entry.asset_id,
                    base_entry.type_name.clone(),
                    dlc_entry.type_name.clone(),
                ));
            }
        }
    }
    mismatches
}

/// Validate that all dependencies declared in the DLC catalog are satisfiable:
/// each dependency must exist either in the DLC catalog itself or in the base catalog.
/// Returns a list of (asset_id, missing_dep_id) for unsatisfied dependencies.
fn validate_dependency_satisfiability(
    base: &dyn Catalog,
    dlc: &dyn Catalog,
) -> Vec<(AssetId, AssetId)> {
    let mut unsatisfied = Vec::new();
    for entry in dlc.all_entries() {
        for dep_id in &entry.dependencies {
            let in_base = base.resolve_id(*dep_id).is_some();
            let in_dlc = dlc.resolve_id(*dep_id).is_some();
            if !in_base && !in_dlc {
                unsatisfied.push((entry.asset_id, *dep_id));
            }
        }
    }
    unsatisfied
}

// ---------------------------------------------------------------------------
// Test 1: dlc_catalog_override_semantics
// ---------------------------------------------------------------------------

#[test]
fn dlc_catalog_override_semantics() {
    let shared_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        shared_id,
        "Texture",
        GroupId(1),
        vec!["textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry = {
        let mut e = make_entry(
            shared_id,
            "Texture",
            GroupId(1),
            vec!["textures/hero.png"],
            vec![],
            vec![],
        );
        e.compressed_size = 999;
        e.uncompressed_size = 2000;
        e
    };

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_toml = entries_to_toml(&[dlc_entry], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(base_catalog));
    composable.add(Box::new(dlc_catalog));

    let resolved_by_id = composable
        .resolve_id(shared_id)
        .expect("should resolve by id");
    assert_eq!(
        resolved_by_id.compressed_size, 999,
        "DLC entry should override base for resolve_id"
    );
    assert_eq!(resolved_by_id.uncompressed_size, 2000);

    let resolved_by_key = composable
        .resolve_key("textures/hero.png")
        .expect("should resolve by key");
    assert_eq!(
        resolved_by_key.compressed_size, 999,
        "DLC entry should override base for resolve_key"
    );
}

// ---------------------------------------------------------------------------
// Test 2: dlc_new_assets_loadable
// ---------------------------------------------------------------------------

#[test]
fn dlc_new_assets_loadable() {
    let base_id = AssetId::new();
    let dlc_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        base_id,
        "Texture",
        GroupId(1),
        vec!["textures/base.png"],
        vec!["core"],
        vec![],
    );
    let dlc_entry = make_entry(
        dlc_id,
        "Mesh",
        GroupId(1),
        vec!["meshes/dlc_sword.mesh"],
        vec!["dlc_weapons"],
        vec![],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_toml = entries_to_toml(&[dlc_entry], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(base_catalog));
    composable.add(Box::new(dlc_catalog));

    let base_resolved = composable.resolve_id(base_id);
    assert!(base_resolved.is_some(), "base asset should still resolve");
    assert_eq!(base_resolved.unwrap().type_name, "Texture");

    let dlc_resolved = composable.resolve_id(dlc_id);
    assert!(dlc_resolved.is_some(), "DLC-only asset should resolve");
    assert_eq!(dlc_resolved.unwrap().type_name, "Mesh");

    let by_key = composable.resolve_key("meshes/dlc_sword.mesh");
    assert!(by_key.is_some(), "DLC asset should resolve by key");
    assert_eq!(by_key.unwrap().asset_id, dlc_id);

    let dlc_labels = composable.resolve_label("dlc_weapons");
    assert_eq!(dlc_labels.len(), 1);
    assert_eq!(dlc_labels[0].asset_id, dlc_id);

    let core_labels = composable.resolve_label("core");
    assert_eq!(core_labels.len(), 1);
    assert_eq!(core_labels[0].asset_id, base_id);
}

// ---------------------------------------------------------------------------
// Test 3: dlc_type_mismatch_detected
// ---------------------------------------------------------------------------

#[test]
fn dlc_type_mismatch_detected() {
    let shared_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        shared_id,
        "Texture",
        GroupId(1),
        vec!["textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry_mismatch = make_entry(
        shared_id,
        "Mesh",
        GroupId(1),
        vec!["textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry_ok = make_entry(
        shared_id,
        "Texture",
        GroupId(1),
        vec!["textures/hero.png"],
        vec![],
        vec![],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_mismatch_toml = entries_to_toml(&[dlc_entry_mismatch], groups);
    let dlc_ok_toml = entries_to_toml(&[dlc_entry_ok], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_mismatch = TomlCatalog::from_toml(&dlc_mismatch_toml).expect("dlc parse failed");
    let dlc_ok = TomlCatalog::from_toml(&dlc_ok_toml).expect("dlc ok parse failed");

    let mismatches = validate_type_consistency(&base_catalog, &dlc_mismatch);
    assert_eq!(mismatches.len(), 1, "should detect one type mismatch");
    assert_eq!(mismatches[0].0, shared_id);
    assert_eq!(mismatches[0].1, "Texture");
    assert_eq!(mismatches[0].2, "Mesh");

    let no_mismatches = validate_type_consistency(&base_catalog, &dlc_ok);
    assert!(
        no_mismatches.is_empty(),
        "matching types should produce no mismatches"
    );
}

// ---------------------------------------------------------------------------
// Test 4: dlc_label_merge
// ---------------------------------------------------------------------------

#[test]
fn dlc_label_merge() {
    let id_a = AssetId::new();
    let id_b = AssetId::new();
    let id_c = AssetId::new();
    let group = make_group(1);

    let base_entries = vec![
        make_entry(
            id_a,
            "Mesh",
            GroupId(1),
            vec!["meshes/a.mesh"],
            vec!["level_1"],
            vec![],
        ),
        make_entry(
            id_b,
            "Texture",
            GroupId(1),
            vec!["textures/b.png"],
            vec!["level_1"],
            vec![],
        ),
    ];

    let dlc_entries = vec![make_entry(
        id_c,
        "Audio",
        GroupId(1),
        vec!["audio/c.ogg"],
        vec!["level_1"],
        vec![],
    )];

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&base_entries, groups);
    let dlc_toml = entries_to_toml(&dlc_entries, groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(base_catalog));
    composable.add(Box::new(dlc_catalog));

    let level_1 = composable.resolve_label("level_1");
    assert_eq!(
        level_1.len(),
        3,
        "label merge should return all 3 entries from base + DLC"
    );

    let resolved_ids: HashSet<AssetId> = level_1.iter().map(|e| e.asset_id).collect();
    assert!(
        resolved_ids.contains(&id_a),
        "base asset A should be present"
    );
    assert!(
        resolved_ids.contains(&id_b),
        "base asset B should be present"
    );
    assert!(
        resolved_ids.contains(&id_c),
        "DLC asset C should be present"
    );
}

// ---------------------------------------------------------------------------
// Test 5: dlc_binary_catalog_round_trip
// ---------------------------------------------------------------------------

#[test]
fn dlc_binary_catalog_round_trip() {
    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let group = make_group(1);

    let entries = vec![
        make_entry(
            id1,
            "Mesh",
            GroupId(1),
            vec!["meshes/hero.mesh"],
            vec!["level_1"],
            vec![id2],
        ),
        make_entry(
            id2,
            "Texture",
            GroupId(1),
            vec!["textures/hero.png"],
            vec!["level_1", "level_2"],
            vec![],
        ),
    ];
    let groups = vec![group];

    let toml_str = entries_to_toml(&entries, &groups);
    let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml parse failed");

    let binary_bytes = BinaryCatalog::encode(&entries, &groups);
    let binary_catalog = BinaryCatalog::from_bytes(&binary_bytes).expect("binary parse failed");

    for entry in &entries {
        let from_toml = toml_catalog
            .resolve_id(entry.asset_id)
            .expect("toml: id not found");
        let from_binary = binary_catalog
            .resolve_id(entry.asset_id)
            .expect("binary: id not found");

        assert_eq!(from_toml.asset_id, from_binary.asset_id);
        assert_eq!(from_toml.type_name, from_binary.type_name);
        assert_eq!(from_toml.content_group, from_binary.content_group);
        assert_eq!(from_toml.offset, from_binary.offset);
        assert_eq!(from_toml.compressed_size, from_binary.compressed_size);
        assert_eq!(from_toml.uncompressed_size, from_binary.uncompressed_size);
        assert_eq!(from_toml.dependencies, from_binary.dependencies);
        assert_eq!(from_toml.keys, from_binary.keys);
        assert_eq!(from_toml.labels, from_binary.labels);
    }

    for key in &["meshes/hero.mesh", "textures/hero.png"] {
        let from_toml = toml_catalog.resolve_key(key).expect("toml: key not found");
        let from_binary = binary_catalog
            .resolve_key(key)
            .expect("binary: key not found");
        assert_eq!(from_toml.asset_id, from_binary.asset_id);
    }

    for label in &["level_1", "level_2"] {
        let toml_entries = toml_catalog.resolve_label(label);
        let binary_entries = binary_catalog.resolve_label(label);
        assert_eq!(
            toml_entries.len(),
            binary_entries.len(),
            "label '{}' count mismatch between TOML and binary",
            label
        );
    }

    let toml_g = toml_catalog
        .group_descriptor(GroupId(1))
        .expect("toml: group not found");
    let binary_g = binary_catalog
        .group_descriptor(GroupId(1))
        .expect("binary: group not found");
    assert_eq!(toml_g.id, binary_g.id);
    assert_eq!(toml_g.file, binary_g.file);
    assert_eq!(toml_g.compression, binary_g.compression);

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(binary_catalog));
    let resolved = composable.resolve_key("meshes/hero.mesh");
    assert!(
        resolved.is_some(),
        "binary catalog works inside ComposableCatalog"
    );
    assert_eq!(resolved.unwrap().asset_id, id1);
}

// ---------------------------------------------------------------------------
// Test 6: dlc_reload_overridden_asset
// ---------------------------------------------------------------------------

#[test]
fn dlc_reload_overridden_asset() {
    let asset_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        asset_id,
        "TextAsset",
        GroupId(1),
        vec!["data/greeting.txt"],
        vec![],
        vec![],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(std::slice::from_ref(&base_entry), groups);
    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");

    let mut provider = MemoryProvider::new();
    provider.insert(asset_id, b"hello base".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(base_catalog);
    server.add_provider(provider);

    let handle = server.load::<TextAsset>(asset_id);
    wait_for_handle_loaded(&handle);

    let loaded = handle.get().expect("should be loaded");
    assert_eq!(loaded.content, "hello base");

    let dlc_entry = {
        let mut e = base_entry;
        e.compressed_size = 128;
        e
    };
    let dlc_toml = entries_to_toml(&[dlc_entry], groups);
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");
    server.add_catalog(dlc_catalog);

    let new_bytes = b"hello dlc";
    server
        .perform_reload(asset_id, new_bytes)
        .expect("reload should succeed");

    assert_eq!(handle.state(), HandleState::Loaded);
    let reloaded = handle.get().expect("should still be loaded after reload");
    assert_eq!(reloaded.content, "hello dlc");

    let events = server.drain_events();
    let has_reloaded_event = events
        .iter()
        .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id));
    assert!(
        has_reloaded_event,
        "should have emitted a Reloaded event for the asset"
    );
}

// ---------------------------------------------------------------------------
// Test 7: dlc_dependency_satisfiability
// ---------------------------------------------------------------------------

#[test]
fn dlc_dependency_satisfiability() {
    let base_texture_id = AssetId::new();
    let dlc_mesh_id = AssetId::new();
    let nonexistent_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        base_texture_id,
        "Texture",
        GroupId(1),
        vec!["textures/shared.png"],
        vec![],
        vec![],
    );
    let dlc_entry_valid = make_entry(
        dlc_mesh_id,
        "Mesh",
        GroupId(1),
        vec!["meshes/dlc.mesh"],
        vec![],
        vec![base_texture_id],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_valid_toml = entries_to_toml(&[dlc_entry_valid], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_valid_catalog = TomlCatalog::from_toml(&dlc_valid_toml).expect("dlc parse failed");

    let unsatisfied = validate_dependency_satisfiability(&base_catalog, &dlc_valid_catalog);
    assert!(
        unsatisfied.is_empty(),
        "DLC asset depending on base asset should be valid"
    );

    let dlc_entry_broken = make_entry(
        dlc_mesh_id,
        "Mesh",
        GroupId(1),
        vec!["meshes/dlc.mesh"],
        vec![],
        vec![nonexistent_id],
    );
    let dlc_broken_toml = entries_to_toml(&[dlc_entry_broken], groups);
    let dlc_broken_catalog = TomlCatalog::from_toml(&dlc_broken_toml).expect("dlc parse failed");

    let unsatisfied = validate_dependency_satisfiability(&base_catalog, &dlc_broken_catalog);
    assert_eq!(
        unsatisfied.len(),
        1,
        "DLC asset depending on nonexistent asset should be flagged"
    );
    assert_eq!(unsatisfied[0].0, dlc_mesh_id);
    assert_eq!(unsatisfied[0].1, nonexistent_id);
}

// ---------------------------------------------------------------------------
// Test 8: dlc_multiple_catalogs_layering
// ---------------------------------------------------------------------------

#[test]
fn dlc_multiple_catalogs_layering() {
    let shared_id = AssetId::new();
    let dlc1_only_id = AssetId::new();
    let dlc2_only_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        shared_id,
        "Texture",
        GroupId(1),
        vec!["textures/hero.png"],
        vec!["base_label"],
        vec![],
    );
    let dlc1_override = {
        let mut e = make_entry(
            shared_id,
            "Texture",
            GroupId(1),
            vec!["textures/hero.png"],
            vec!["dlc1_label"],
            vec![],
        );
        e.compressed_size = 200;
        e
    };
    let dlc1_new = make_entry(
        dlc1_only_id,
        "Audio",
        GroupId(1),
        vec!["audio/dlc1.ogg"],
        vec!["dlc1_label"],
        vec![],
    );
    let dlc2_override = {
        let mut e = make_entry(
            shared_id,
            "Texture",
            GroupId(1),
            vec!["textures/hero.png"],
            vec!["dlc2_label"],
            vec![],
        );
        e.compressed_size = 300;
        e
    };
    let dlc2_new = make_entry(
        dlc2_only_id,
        "Shader",
        GroupId(1),
        vec!["shaders/dlc2.wgsl"],
        vec!["dlc2_label"],
        vec![],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc1_toml = entries_to_toml(&[dlc1_override, dlc1_new], groups);
    let dlc2_toml = entries_to_toml(&[dlc2_override, dlc2_new], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc1_catalog = TomlCatalog::from_toml(&dlc1_toml).expect("dlc1 parse failed");
    let dlc2_catalog = TomlCatalog::from_toml(&dlc2_toml).expect("dlc2 parse failed");

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(base_catalog));
    composable.add(Box::new(dlc1_catalog));
    composable.add(Box::new(dlc2_catalog));

    let resolved = composable
        .resolve_id(shared_id)
        .expect("shared asset should resolve");
    assert_eq!(
        resolved.compressed_size, 300,
        "DLC2 (last added) should win over DLC1 and base"
    );

    let by_key = composable
        .resolve_key("textures/hero.png")
        .expect("key should resolve");
    assert_eq!(
        by_key.compressed_size, 300,
        "key lookup should also return DLC2 version"
    );

    let dlc1_asset = composable
        .resolve_id(dlc1_only_id)
        .expect("DLC1-only asset should resolve");
    assert_eq!(dlc1_asset.type_name, "Audio");

    let dlc2_asset = composable
        .resolve_id(dlc2_only_id)
        .expect("DLC2-only asset should resolve");
    assert_eq!(dlc2_asset.type_name, "Shader");

    let all = composable.all_entries();
    let all_ids: HashSet<AssetId> = all.iter().map(|e| e.asset_id).collect();
    assert!(all_ids.contains(&shared_id));
    assert!(all_ids.contains(&dlc1_only_id));
    assert!(all_ids.contains(&dlc2_only_id));
    assert_eq!(
        all.len(),
        3,
        "all_entries should deduplicate the shared asset"
    );

    let shared_in_all = all.iter().find(|e| e.asset_id == shared_id).unwrap();
    assert_eq!(
        shared_in_all.compressed_size, 300,
        "all_entries should also pick the DLC2 version"
    );
}

// ---------------------------------------------------------------------------
// Test 9: dlc_end_to_end_server_with_memory_provider
// ---------------------------------------------------------------------------

#[test]
fn dlc_end_to_end_server_with_memory_provider() {
    let base_id = AssetId::new();
    let dlc_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        base_id,
        "TextAsset",
        GroupId(1),
        vec!["data/base.txt"],
        vec!["level_1"],
        vec![],
    );
    let dlc_entry = make_entry(
        dlc_id,
        "TextAsset",
        GroupId(1),
        vec!["data/dlc.txt"],
        vec!["level_1"],
        vec![],
    );

    let groups = std::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_toml = entries_to_toml(&[dlc_entry], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");

    let mut provider = MemoryProvider::new();
    provider.insert(base_id, b"base content".to_vec());
    provider.insert(dlc_id, b"dlc content".to_vec());

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(base_catalog);
    server.add_catalog(dlc_catalog);
    server.add_provider(provider);

    let base_handle = server.load::<TextAsset>(base_id);
    let dlc_handle = server.load::<TextAsset>(dlc_id);

    wait_for_handle_loaded(&base_handle);
    wait_for_handle_loaded(&dlc_handle);

    assert_eq!(base_handle.get().unwrap().content, "base content");
    assert_eq!(dlc_handle.get().unwrap().content, "dlc content");

    let base_by_key = server
        .load_key::<TextAsset>("data/base.txt")
        .expect("base key should resolve");
    assert_eq!(base_by_key.id(), base_id);
    assert_eq!(base_by_key.state(), HandleState::Loaded);

    let dlc_by_key = server
        .load_key::<TextAsset>("data/dlc.txt")
        .expect("dlc key should resolve");
    assert_eq!(dlc_by_key.id(), dlc_id);
    assert_eq!(dlc_by_key.state(), HandleState::Loaded);

    let group = server.load_label("level_1");
    assert_eq!(
        group.total_count(),
        2,
        "load_label should find assets from both base and DLC"
    );
}
