use super::*;

#[test]
fn dlc_catalog_override_semantics() {
    let shared_id = AssetId::new();
    let group = make_group(1);

    let base_entry = make_entry(
        shared_id,
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry = {
        let mut e = make_entry(
            shared_id,
            "acacia.image.texture",
            GroupId(1),
            vec!["project://textures/hero.png"],
            vec![],
            vec![],
        );
        e.compressed_size = 999;
        e.uncompressed_size = 2000;
        e
    };

    let groups = core::slice::from_ref(&group);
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
        .resolve_key("project://textures/hero.png")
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
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/base.png"],
        vec!["core"],
        vec![],
    );
    let dlc_entry = make_entry(
        dlc_id,
        "acacia.mesh.mesh",
        GroupId(1),
        vec!["project://meshes/dlc_sword.mesh"],
        vec!["dlc_weapons"],
        vec![],
    );

    let groups = core::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_toml = entries_to_toml(&[dlc_entry], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_catalog = TomlCatalog::from_toml(&dlc_toml).expect("dlc parse failed");

    let mut composable = ComposableCatalog::new();
    composable.add(Box::new(base_catalog));
    composable.add(Box::new(dlc_catalog));

    let base_resolved = composable.resolve_id(base_id);
    assert!(base_resolved.is_some(), "base asset should still resolve");
    assert_eq!(base_resolved.unwrap().type_name, "acacia.image.texture");

    let dlc_resolved = composable.resolve_id(dlc_id);
    assert!(dlc_resolved.is_some(), "DLC-only asset should resolve");
    assert_eq!(dlc_resolved.unwrap().type_name, "acacia.mesh.mesh");

    let by_key = composable.resolve_key("project://meshes/dlc_sword.mesh");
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
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry_mismatch = make_entry(
        shared_id,
        "acacia.mesh.mesh",
        GroupId(1),
        vec!["project://textures/hero.png"],
        vec![],
        vec![],
    );
    let dlc_entry_ok = make_entry(
        shared_id,
        "acacia.image.texture",
        GroupId(1),
        vec!["project://textures/hero.png"],
        vec![],
        vec![],
    );

    let groups = core::slice::from_ref(&group);
    let base_toml = entries_to_toml(&[base_entry], groups);
    let dlc_mismatch_toml = entries_to_toml(&[dlc_entry_mismatch], groups);
    let dlc_ok_toml = entries_to_toml(&[dlc_entry_ok], groups);

    let base_catalog = TomlCatalog::from_toml(&base_toml).expect("base parse failed");
    let dlc_mismatch = TomlCatalog::from_toml(&dlc_mismatch_toml).expect("dlc parse failed");
    let dlc_ok = TomlCatalog::from_toml(&dlc_ok_toml).expect("dlc ok parse failed");

    let mismatches = validate_type_consistency(&base_catalog, &dlc_mismatch);
    assert_eq!(mismatches.len(), 1, "should detect one type mismatch");
    assert_eq!(mismatches[0].0, shared_id);
    assert_eq!(mismatches[0].1, "acacia.image.texture");
    assert_eq!(mismatches[0].2, "acacia.mesh.mesh");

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
            "acacia.mesh.mesh",
            GroupId(1),
            vec!["project://meshes/a.mesh"],
            vec!["level_1"],
            vec![],
        ),
        make_entry(
            id_b,
            "acacia.image.texture",
            GroupId(1),
            vec!["project://textures/b.png"],
            vec!["level_1"],
            vec![],
        ),
    ];

    let dlc_entries = vec![make_entry(
        id_c,
        "Audio",
        GroupId(1),
        vec!["project://audio/c.ogg"],
        vec!["level_1"],
        vec![],
    )];

    let groups = core::slice::from_ref(&group);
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
            "acacia.mesh.mesh",
            GroupId(1),
            vec!["project://meshes/hero.mesh"],
            vec!["level_1"],
            vec![id2],
        ),
        make_entry(
            id2,
            "acacia.image.texture",
            GroupId(1),
            vec!["project://textures/hero.png"],
            vec!["level_1", "level_2"],
            vec![],
        ),
    ];
    let groups = vec![group];

    let toml_str = entries_to_toml(&entries, &groups);
    let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml parse failed");

    let binary_bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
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

    for key in &["project://meshes/hero.mesh", "project://textures/hero.png"] {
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
    let resolved = composable.resolve_key("project://meshes/hero.mesh");
    assert!(
        resolved.is_some(),
        "binary catalog works inside ComposableCatalog"
    );
    assert_eq!(resolved.unwrap().asset_id, id1);
}

// ---------------------------------------------------------------------------
// Test 6: dlc_reload_overridden_asset
// ---------------------------------------------------------------------------
