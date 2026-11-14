#[cfg(feature = "managed-scripting")]
#[test]
fn load_materializes_forward_reference_cycles_in_one_transaction_and_save_preserves_them() {
    const TYPE_ID: u64 = 0xa100;
    let mut world = setup_world();
    install_script_field_map(&mut world, serialized_reference_field_map());
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [2, 0, 0, 0, 0, 0, 0, 0]

[node.refs.2]
type_id = "41216"
fixed = [1, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let loaded = load_node(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("reference table must materialize directly on the entity");
    assert_eq!(table.len(), 2);
    assert_eq!(table.entity(), Some(entity));
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        TYPE_ID
    );
    drop(table);
    world
        .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap()
        .insert_authored_fields(
            "game::Native".to_string(),
            acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        );

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Saved References",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);
    assert!(saved.nodes[0].scripts.contains_key("game::Native"));
    assert_eq!(
        saved.nodes[0].refs,
        parse_node_file(&source).unwrap().nodes[0].refs
    );
    let mut reloaded = setup_world();
    install_script_field_map(&mut reloaded, serialized_reference_field_map());
    let loaded = load_node(
        &mut reloaded,
        &setup_registry(),
        &crate::to_toml_string(&saved).unwrap(),
    )
    .unwrap();
    let resaved = save_node(
        &reloaded,
        &setup_registry(),
        saved.header.id,
        "Reloaded References",
        &loaded.all_entities,
    )
    .unwrap();
    assert_eq!(resaved.nodes[0].refs, saved.nodes[0].refs);
    assert_eq!(resaved.nodes[0].scripts, saved.nodes[0].scripts);
}

#[cfg(feature = "managed-scripting")]
#[test]
fn reusable_node_instantiation_materializes_a_fresh_bound_reference_table() {
    let mut world = setup_world();
    install_script_field_map(&mut world, serialized_reference_field_map());
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [1, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let node_file = parse_node_file(&source).unwrap();
    let loaded = instantiate_node_file(&mut world, &setup_registry(), &node_file, None).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.entity(), Some(entity));
    assert_eq!(table.len(), 1);
}

#[cfg(feature = "managed-scripting")]
#[test]
fn load_then_save_collects_preexisting_orphan_cycle_and_keeps_shared_reachable_cycle() {
    let mut source = valid_reference_node_file();
    source.nodes[0]
        .refs
        .insert(
            8,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 9, &[], &[], &[], &[]),
        )
        .unwrap();
    source.nodes[0]
        .refs
        .insert(
            9,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 8, &[], &[], &[], &[]),
        )
        .unwrap();

    let mut world = setup_world();
    install_script_field_map(&mut world, missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(8).unwrap())
        .is_none());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(9).unwrap())
        .is_none());

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Swept",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);
    assert!(saved.nodes[0].refs.get(1).is_some());
    assert!(saved.nodes[0].refs.get(4).is_some());
    assert!(saved.nodes[0].refs.get(8).is_none());
    assert!(saved.nodes[0].refs.get(9).is_none());
}

#[cfg(feature = "managed-scripting")]
fn install_generic_reference_component(
    file: &mut crate::file::NodeFile,
    registry: &NodeComponentRegistry,
    root: i64,
) {
    file.nodes[0].scripts.clear();
    let descriptor = registry.get_by_name("GenericReferenceOwner").unwrap();
    let fields = acacia_binary::Table::from_iter([("Root".to_string(), acacia_binary::Value::Integer(root))]);
    let payload = crate::file::encode_component_payload(
        &descriptor.component_descriptor,
        acacia_binary::Value::Table(fields),
    )
    .unwrap();
    file.nodes[0].components.insert(
        crate::file::component_storage_key(descriptor.descriptor.id),
        payload,
    );
}

#[cfg(feature = "managed-scripting")]
#[test]
fn generic_component_owner_roots_use_the_authoritative_layout() {
    let registry = setup_reference_component_registry();
    let mut source = valid_reference_node_file();
    install_generic_reference_component(&mut source, &registry, 4);
    let mut world = setup_world();
    world.register_component::<GenericReferenceOwner>("GenericReferenceOwner");
    install_script_field_map(&mut world, missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &registry, &source).unwrap();
    let entity = loaded.all_entities[0];
    assert_eq!(
        world
            .get_component::<GenericReferenceOwner>(entity)
            .unwrap()
            .root,
        4
    );
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    let saved = save_node(
        &world,
        &registry,
        Uuid::from_u128(0x99),
        "Generic owner",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);
}

#[cfg(feature = "managed-scripting")]
#[test]
fn generic_component_api_and_field_map_layout_mismatch_fails_before_spawning() {
    let registry = setup_incomplete_reference_component_registry();
    let mut source = valid_reference_node_file();
    install_generic_reference_component(&mut source, &registry, 4);
    let mut world = setup_world();
    world.register_component::<GenericReferenceOwner>("GenericReferenceOwner");
    install_script_field_map(&mut world, missing_type_reference_field_map());
    let error = load_node_file(&mut world, &registry, &source).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("no matching API reference leaf"));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "managed-scripting")]
fn add_orphan_self_cycle(table: &mut acacia_scripting_core::ScriptReferenceTable) -> u64 {
    let initial = surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 0, &[], &[], &[], &[]);
    let id = table
        .insert(
            initial.type_id(),
            acacia_scripting_core::ReferencePayload::new(
                initial.fixed().to_vec(),
                initial.dynamic().clone(),
            ),
        )
        .unwrap();
    let cycle = surviving_reference_entry(SURVIVING_REFERENCE_TYPE, id.get(), &[], &[], &[], &[]);
    table
        .replace_payload(
            id,
            acacia_scripting_core::ReferencePayload::new(
                cycle.fixed().to_vec(),
                cycle.dynamic().clone(),
            ),
        )
        .unwrap();
    id.get()
}

#[cfg(feature = "managed-scripting")]
fn install_live_existing_native_reference_owner(world: &mut World, entity: acacia_core::Entity) {
    use acacia_scripting_core::{
        CallbackMask, FfiEntity, GCHandle, ManagedScriptEntry, ManagedScriptStore, ScriptSlot,
        ScriptTypeId, ScriptTypeMap,
    };

    let root = 4u64.to_le_bytes();
    let mut script_types = ScriptTypeMap::new();
    let script_type_id = ScriptTypeId(REFERENCE_SCRIPT_TYPE);
    let field_map = world
        .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        .expect("reference script metadata must be installed before registration");
    let layout_fingerprint = field_map
        .get_by_id(script_type_id.0)
        .map(|entry| entry.layout_fingerprint)
        .expect("reference script metadata must be installed before registration");
    drop(field_map);
    script_types.register(
        script_type_id,
        REFERENCE_SCRIPT_NAME.to_string(),
        layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 8, 8, 8);
    world.insert_resource(script_types);

    let slot = ScriptSlot::new(GCHandle(1), FfiEntity::from(entity).0, CallbackMask::ALL);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, root.to_vec()),
            root.len(),
        )
        .unwrap();
    world.insert_resource(store);
}

#[cfg(feature = "managed-scripting")]
#[test]
fn save_roots_from_authored_materialized_and_existing_native_script_owners() {
    for origin in ["authored", "materialized", "existing-native"] {
        let mut world = setup_world();
        install_script_field_map(&mut world, missing_type_reference_field_map());
        let loaded =
            load_node_file(&mut world, &setup_registry(), &valid_reference_node_file()).unwrap();
        let entity = loaded.all_entities[0];
        let orphan = add_orphan_self_cycle(
            world
                .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(entity)
                .unwrap(),
        );
        match origin {
            "authored" => {}
            "materialized" => world
                .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
                .unwrap()
                .insert_materialized(
                    REFERENCE_SCRIPT_NAME.to_string(),
                    4u64.to_le_bytes().to_vec(),
                ),
            "existing-native" => {
                world
                    .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
                    .unwrap()
                    .insert_existing_native(REFERENCE_SCRIPT_NAME.to_string());
                install_live_existing_native_reference_owner(&mut world, entity);
            }
            _ => unreachable!(),
        }

        let saved = save_node(
            &world,
            &setup_registry(),
            Uuid::from_u128(0x99),
            origin,
            &[entity],
        )
        .unwrap();
        assert_eq!(saved.nodes[0].refs.len(), 2, "{origin}");
        assert!(saved.nodes[0].refs.get(1).is_some(), "{origin}");
        assert!(saved.nodes[0].refs.get(4).is_some(), "{origin}");
        assert!(saved.nodes[0].refs.get(orphan).is_none(), "{origin}");
    }
}

#[cfg(feature = "managed-scripting")]
#[test]
fn unknown_reference_owners_fail_load_and_save_transactionally() {
    let mut unknown_script = valid_reference_node_file();
    unknown_script.nodes[0].scripts.insert(
        "Game.UnknownOwner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut script_world = setup_world();
    install_script_field_map(&mut script_world, missing_type_reference_field_map());
    let error = load_node_file(&mut script_world, &setup_registry(), &unknown_script).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert!(script_world.lookup_by_id(Uuid::from_u128(0x10)).is_none());

    let mut unknown_component = valid_reference_node_file();
    unknown_component.nodes[0].components.insert(
        "00000000-0000-0000-0000-00000000ffff".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut component_world = setup_world();
    install_script_field_map(&mut component_world, missing_type_reference_field_map());
    let error =
        load_node_file(&mut component_world, &setup_registry(), &unknown_component).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert!(component_world
        .lookup_by_id(Uuid::from_u128(0x10))
        .is_none());

    let mut save_world = setup_world();
    install_script_field_map(&mut save_world, missing_type_reference_field_map());
    let loaded = load_node_file(
        &mut save_world,
        &setup_registry(),
        &valid_reference_node_file(),
    )
    .unwrap();
    let entity = loaded.all_entities[0];
    save_world
        .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap()
        .insert_authored_fields(
            "Game.UnknownOwner".to_string(),
            acacia_binary::binary_value::encode_table(&acacia_binary::Table::from_iter([(
                "Value".to_string(),
                acacia_binary::Value::Integer(7),
            )])).unwrap(),
        );
    let before_len = save_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap()
        .len();
    let error = save_node(
        &save_world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Unknown owner",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert_eq!(
        save_world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap()
            .len(),
        before_len
    );
    assert!(save_world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap()
        .scripts
        .contains_key("Game.UnknownOwner"));
}

#[cfg(feature = "managed-scripting")]
#[test]
fn nonempty_reference_save_rejects_hidden_pending_owner_failures() {
    for case in [
        "materialized-size",
        "existing-native-without-live",
        "missing-layout",
        "invalid-fields",
    ] {
        let mut world = setup_world();
        install_script_field_map(&mut world, missing_type_reference_field_map());
        let loaded =
            load_node_file(&mut world, &setup_registry(), &valid_reference_node_file()).unwrap();
        let entity = loaded.all_entities[0];
        let pending = world
            .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
            .unwrap();
        match case {
            "materialized-size" => {
                pending.insert_materialized(REFERENCE_SCRIPT_NAME.to_string(), vec![1, 2, 3])
            }
            "existing-native-without-live" => {
                pending.insert_existing_native(REFERENCE_SCRIPT_NAME.to_string())
            }
            "missing-layout" => {
                pending.insert_materialized("Game.UnknownOwner".to_string(), Vec::new())
            }
            "invalid-fields" => pending.insert_authored_fields(
                REFERENCE_SCRIPT_NAME.to_string(),
                vec![0xff],
            ),
            _ => unreachable!(),
        }
        let before_len = world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap()
            .len();
        let error = save_node(
            &world,
            &setup_registry(),
            Uuid::from_u128(0x99),
            case,
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }), "{case}");
        assert_eq!(
            world
                .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
                .unwrap()
                .len(),
            before_len,
            "{case}"
        );
    }
}

#[cfg(feature = "managed-scripting")]
#[test]
fn instance_reference_override_is_swept_after_expansion() {
    let source = valid_reference_node_file();
    let mut override_refs = source.nodes[0].refs.clone();
    override_refs
        .insert(
            8,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 9, &[], &[], &[], &[]),
        )
        .unwrap();
    override_refs
        .insert(
            9,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 8, &[], &[], &[], &[]),
        )
        .unwrap();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "schema".to_string(),
        acacia_binary::Value::Integer(crate::node_instance::OVERRIDE_SCHEMA),
    );
    overrides.insert(
        "refs".to_string(),
        acacia_binary::to_value(override_refs).unwrap(),
    );
    let world_file = crate::file::NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "Instance references".to_string(),
            format_version: 1,
            settings: crate::file::NodeSettings::default(),
        },
        nodes: vec![crate::file::NodeData {
            id: Uuid::from_u128(0x701),
            name: "Instance".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: None,
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: Some("node_asset://reference-source".into()),
            overrides: Some(overrides),
        }],
    };
    let world_toml = to_toml_string(&world_file).unwrap();
    let mut world = setup_world();
    install_script_field_map(&mut world, missing_type_reference_field_map());
    let loaded = load_node_with_resolver(
        &mut world,
        &setup_registry(),
        &world_toml,
        &mut StaticResolver(source),
    )
    .unwrap();
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(loaded.all_entities[0])
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(8).unwrap())
        .is_none());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(9).unwrap())
        .is_none());
}
