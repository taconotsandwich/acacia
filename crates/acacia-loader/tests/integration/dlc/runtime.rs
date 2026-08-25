use super::*;

#[test]
fn dlc_reload_overridden_asset() {
    let asset_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        asset_id,
        "TextAsset",
        GroupId(1),
        vec!["project://data/greeting.txt"],
        vec![],
        vec![],
    );

    let groups = core::slice::from_ref(&group);
    let base_toml = entries_to_toml(core::slice::from_ref(&base_entry), groups);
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
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/shared.png"],
        vec![],
        vec![],
    );
    let dlc_entry_valid = make_entry(
        dlc_mesh_id,
        "acacia.mesh.mesh",
        GroupId(1),
        vec!["project://meshes/dlc.mesh"],
        vec![],
        vec![base_texture_id],
    );

    let groups = core::slice::from_ref(&group);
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
        "acacia.mesh.mesh",
        GroupId(1),
        vec!["project://meshes/dlc.mesh"],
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
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/hero.png"],
        vec!["base_label"],
        vec![],
    );
    let dlc1_override = {
        let mut e = make_entry(
            shared_id,
            "acacia.image.texture",
            GroupId(1),
            vec!["project://textures/hero.png"],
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
        vec!["project://audio/dlc1.ogg"],
        vec!["dlc1_label"],
        vec![],
    );
    let dlc2_override = {
        let mut e = make_entry(
            shared_id,
            "acacia.image.texture",
            GroupId(1),
            vec!["project://textures/hero.png"],
            vec!["dlc2_label"],
            vec![],
        );
        e.compressed_size = 300;
        e
    };
    let dlc2_new = make_entry(
        dlc2_only_id,
        "acacia.shader.shader",
        GroupId(1),
        vec!["project://shaders/dlc2.wgsl"],
        vec!["dlc2_label"],
        vec![],
    );

    let groups = core::slice::from_ref(&group);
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
        .resolve_key("project://textures/hero.png")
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
    assert_eq!(dlc2_asset.type_name, "acacia.shader.shader");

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
        vec!["project://data/base.txt"],
        vec!["level_1"],
        vec![],
    );
    let dlc_entry = make_entry(
        dlc_id,
        "TextAsset",
        GroupId(1),
        vec!["project://data/dlc.txt"],
        vec!["level_1"],
        vec![],
    );

    let groups = core::slice::from_ref(&group);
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
        .load_key::<TextAsset>("project://data/base.txt")
        .expect("base key should resolve");
    assert_eq!(base_by_key.id(), base_id);
    assert_eq!(base_by_key.state(), HandleState::Loaded);

    let dlc_by_key = server
        .load_key::<TextAsset>("project://data/dlc.txt")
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
