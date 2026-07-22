#[cfg(feature = "scripting")]
#[test]
fn load_rejects_missing_targets_and_layout_mismatches_before_spawning() {
    let invalid_documents = [
        reference_node_toml(
            r#"
[node.refs.1]
type_id = "41216"
fixed = [99, 0, 0, 0, 0, 0, 0, 0]
"#,
        ),
        reference_node_toml(
            r#"
[node.refs.1]
type_id = "41216"
fixed = []
"#,
        ),
    ];

    for source in invalid_documents {
        let mut world = setup_world();
        world.insert_resource(serialized_reference_field_map());
        let error = load_node(&mut world, &setup_registry(), &source).unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }));
        assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "scripting")]
#[test]
fn missing_types_null_every_owner_shape_warn_deterministically_and_save_survivors() {
    let source_file = missing_type_node_file();

    let mut preview_world = setup_world();
    preview_world.insert_resource(missing_type_reference_field_map());
    let mut preview = source_file.clone();
    let prepared =
        prepare_reference_tables(&preview_world, &setup_registry(), &mut preview.nodes).unwrap();
    assert_eq!(
        prepared.warnings,
        vec![
            "Node 00000000-0000-0000-0000-000000000010 dropped serialized reference RID 2 because concrete type ID 0x000000000000beef is absent from the authoritative reference schema".to_string(),
            "Node 00000000-0000-0000-0000-000000000010 dropped serialized reference RID 3 because concrete type ID 0x000000000000bef0 is absent from the authoritative reference schema".to_string(),
        ]
    );
    assert_eq!(prepared.tables.len(), 1);

    let source = to_toml_string(&source_file).unwrap();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("surviving references must attach");
    assert_eq!(table.len(), 2);
    let first = table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .unwrap();
    assert_eq!(first.concrete_type_id(), SURVIVING_REFERENCE_TYPE);
    assert_eq!(first.fixed(), &0u64.to_le_bytes());
    assert_eq!(first.dynamic()["Array"], rid_collection(&[0, 4]));
    assert_eq!(first.dynamic()["List"], aggregate_collection(&[4], 7));
    assert_eq!(first.dynamic()["Lookup"], rid_dictionary(&[(9, 0)]));
    assert_eq!(first.dynamic()["Set"], aggregate_collection(&[0], 7));
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
            .unwrap()
            .fixed(),
        &1u64.to_le_bytes()
    );

    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .expect("authored script fields must remain staged");
    let authored = acacia_scripting_core::field_tlv::decode_value_table(
        &pending.scripts[REFERENCE_SCRIPT_NAME],
    )
    .unwrap();
    assert_eq!(authored["Root"].as_integer(), Some(0));
    assert_eq!(
        authored["Targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_integer().unwrap())
            .collect::<Vec<_>>(),
        vec![0, 4]
    );
    let aggregate_set = authored["AggregateSet"].as_array().unwrap();
    assert_eq!(aggregate_set.len(), 1);
    assert_eq!(
        aggregate_set[0].as_table().unwrap()["Target"].as_integer(),
        Some(0)
    );

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Canonical surviving references",
        &[entity],
    )
    .unwrap();
    let saved_node = &saved.nodes[0];
    assert_eq!(saved_node.refs.len(), 2);
    assert!(saved_node.refs.get(2).is_none());
    assert!(saved_node.refs.get(3).is_none());
    assert_eq!(
        saved_node.refs.get(1).unwrap().type_id(),
        SURVIVING_REFERENCE_TYPE
    );
    assert_eq!(saved_node.refs.get(1).unwrap().fixed(), &0u64.to_le_bytes());
    assert_eq!(
        saved_node.refs.get(1).unwrap().dynamic()["Set"],
        aggregate_collection(&[0], 7)
    );
    let saved_script = saved_node.scripts[REFERENCE_SCRIPT_NAME]
        .as_table()
        .unwrap();
    assert_eq!(saved_script["Root"].as_integer(), Some(0));
    assert_eq!(saved_script["AggregateSet"].as_array().unwrap().len(), 1);

    let packed = crate::binary::write_binary(&source_file).unwrap();
    let unpacked = crate::binary::read_binary(&packed).unwrap();
    let mut packed_world = setup_world();
    packed_world.insert_resource(missing_type_reference_field_map());
    let packed_loaded = load_node_file(&mut packed_world, &setup_registry(), &unpacked).unwrap();
    let packed_table = packed_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(packed_loaded.all_entities[0])
        .unwrap();
    assert_eq!(packed_table.len(), 2);
    assert_eq!(
        packed_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        SURVIVING_REFERENCE_TYPE
    );
}

#[cfg(feature = "scripting")]
#[test]
fn reusable_instantiation_drops_missing_types_into_fresh_canonical_tables() {
    let source = missing_type_node_file();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());

    let first = instantiate_node_file(&mut world, &setup_registry(), &source, None).unwrap();
    let first_entity = first.all_entities[0];
    let first_table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(first_entity)
        .unwrap();
    let first_owner = first_table.owner();
    assert_eq!(first_table.entity(), Some(first_entity));
    assert_eq!(first_table.len(), 2);
    assert_eq!(
        first_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        SURVIVING_REFERENCE_TYPE
    );

    let second = instantiate_node_file(&mut world, &setup_registry(), &source, None).unwrap();
    let second_entity = second.all_entities[0];
    let second_table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(second_entity)
        .unwrap();
    assert_eq!(second_table.entity(), Some(second_entity));
    assert_eq!(second_table.len(), 2);
    assert_ne!(second_table.owner(), first_owner);
    assert_ne!(first_entity, second_entity);
}

#[cfg(feature = "scripting")]
#[test]
fn all_missing_reference_entries_leave_no_empty_table_and_null_script_roots() {
    let mut source = missing_type_node_file();
    let mut refs = crate::file::SerializedReferenceTable::new();
    refs.insert(
        2,
        crate::file::SerializedReferenceEntry::new(
            MISSING_REFERENCE_TYPE,
            vec![0xff],
            std::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    source.nodes[0].refs = refs;
    let mut script = acacia_binary::Table::new();
    script.insert("Root".to_string(), acacia_binary::Value::Integer(2));
    source.nodes[0].scripts.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        acacia_binary::Value::Table(script),
    );

    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    assert!(world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .is_none());
    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap();
    let authored = acacia_scripting_core::field_tlv::decode_value_table(
        &pending.scripts[REFERENCE_SCRIPT_NAME],
    )
    .unwrap();
    assert_eq!(authored["Root"].as_integer(), Some(0));

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "All missing",
        &[entity],
    )
    .unwrap();
    assert!(saved.nodes[0].refs.is_empty());
}

#[cfg(feature = "scripting")]
#[test]
fn missing_type_repair_keeps_other_reference_failures_transactional() {
    let empty_entry = |type_id, next| surviving_reference_entry(type_id, next, &[], &[], &[], &[]);
    let file_with = |refs: crate::file::SerializedReferenceTable, scripts: acacia_binary::Table| {
        let mut file = missing_type_node_file();
        file.nodes[0].refs = refs;
        file.nodes[0].scripts = scripts;
        file
    };
    let no_scripts = acacia_binary::Table::new();
    let mut invalid_files = Vec::new();

    let mut missing_target = crate::file::SerializedReferenceTable::new();
    missing_target
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 99))
        .unwrap();
    invalid_files.push(file_with(missing_target, no_scripts.clone()));

    let valid = empty_entry(SURVIVING_REFERENCE_TYPE, 0);
    let mut fixed_layout = crate::file::SerializedReferenceTable::new();
    fixed_layout
        .insert(
            1,
            crate::file::SerializedReferenceEntry::new(
                SURVIVING_REFERENCE_TYPE,
                Vec::new(),
                valid.dynamic().clone(),
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(fixed_layout, no_scripts.clone()));

    let mut malformed_dynamic = valid.dynamic().clone();
    malformed_dynamic.insert("Array".to_string(), vec![1, 0, 0]);
    let mut malformed = crate::file::SerializedReferenceTable::new();
    malformed
        .insert(
            1,
            crate::file::SerializedReferenceEntry::new(
                SURVIVING_REFERENCE_TYPE,
                0u64.to_le_bytes().to_vec(),
                malformed_dynamic,
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(malformed, no_scripts.clone()));

    let mut mismatch = crate::file::SerializedReferenceTable::new();
    mismatch
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 2))
        .unwrap();
    mismatch
        .insert(
            2,
            crate::file::SerializedReferenceEntry::new(
                OTHER_REFERENCE_TYPE,
                0u64.to_le_bytes().to_vec(),
                std::collections::BTreeMap::new(),
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(mismatch, no_scripts.clone()));

    let mut valid_refs = crate::file::SerializedReferenceTable::new();
    valid_refs
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 0))
        .unwrap();
    let mut invalid_script = acacia_binary::Table::new();
    let mut invalid_script_fields = acacia_binary::Table::new();
    invalid_script_fields.insert("Root".to_string(), acacia_binary::Value::Integer(99));
    invalid_script.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        acacia_binary::Value::Table(invalid_script_fields),
    );
    invalid_files.push(file_with(valid_refs, invalid_script));

    for invalid in invalid_files {
        let mut world = setup_world();
        world.insert_resource(missing_type_reference_field_map());
        let error = load_node_file(&mut world, &setup_registry(), &invalid).unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }));
        assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "scripting")]
#[test]
fn load_never_drops_reference_tables_when_the_field_map_is_missing() {
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [0, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let mut world = setup_world();
    let error = load_node(&mut world, &setup_registry(), &source).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceFieldMapRequired { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

struct StaticResolver(NodeFile);
impl crate::node_instance::NodeInstanceResolver for StaticResolver {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

fn health_component(hp: i64, max_hp: i64) -> acacia_binary::Value {
    let mut health = acacia_binary::Table::new();
    health.insert("hp".to_string(), acacia_binary::Value::Integer(hp));
    health.insert("max_hp".to_string(), acacia_binary::Value::Integer(max_hp));
    let mut comps = acacia_binary::Table::new();
    comps.insert("Health".to_string(), acacia_binary::Value::Table(health));
    acacia_binary::Value::Table(comps)
}

#[test]
fn load_node_with_resolver_expands_instance_and_applies_override() {
    let mut world = setup_world();
    NodeInstance::register(&mut world);
    NodeInstanceSource::register(&mut world);
    let registry = setup_registry();

    // NodeAsset: one root "Grunt" with Health { hp = 10, max_hp = 100 }.
    let node_asset = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x500),
            name: "enemy".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x501),
            name: "Grunt".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: health_component(10, 100).as_table().cloned().unwrap(),
            scripts: acacia_binary::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    let instance_id = Uuid::from_u128(0xF00);
    let world_toml = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "world"
format_version = 1

[[node]]
id = "{instance_id}"
name = "EnemyInstance"
dimension = "3d"
instance = "node_asset://enemy"

[node.transform_3d]
position = [10.0, 0.0, -5.0]

[node.overrides]
schema = 1

[node.overrides.components.Health]
max_hp = 50
"#
    );

    let mut resolver = StaticResolver(node_asset);
    let result =
        load_node_with_resolver(&mut world, &registry, &world_toml, &mut resolver).unwrap();
    assert_eq!(result.all_entities.len(), 1);

    let entity = world
        .lookup_by_id(instance_id)
        .expect("instance root spawned");
    let health = world
        .get_component::<Health>(entity)
        .expect("Health merged");
    assert_eq!(health.max_hp, 50, "override applied");
    assert_eq!(health.hp, 10, "node_asset baseline preserved");

    let instance = world
        .get_component::<NodeInstance>(entity)
        .expect("NodeInstance on root");
    assert_eq!(instance.source_path, "node_asset://enemy");

    let source = world
        .get_component::<NodeInstanceSource>(entity)
        .expect("NodeInstanceSource on member");
    assert_eq!(source.source_node, Uuid::from_u128(0x501));
    assert_eq!(source.instance_root, entity);

    // Placement transform comes from the instance node, not the node_asset.
    let local = world.get_component::<LocalTransform3D>(entity).unwrap();
    assert_eq!(local.position, Vec3::new(10.0, 0.0, -5.0));
}

#[cfg(feature = "scripting")]
#[test]
fn load_node_with_resolver_rejects_scripted_instances_without_field_map() {
    let mut world = setup_world();
    let registry = setup_registry();
    let mut source_scripts = acacia_binary::Table::new();
    source_scripts.insert(
        "Game.Script".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "OldValue".into(),
            acacia_binary::Value::Integer(1),
        )])),
    );
    let source = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "scripted".into(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x701),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: source_scripts,
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };
    let world_toml = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000702"
name = "world"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000703"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides]
schema = 1

[node.overrides.scripts."Game.Script"]
NewValue = 2
"#;

    let error = load_node_with_resolver(
        &mut world,
        &registry,
        world_toml,
        &mut StaticResolver(source),
    )
    .expect_err("scripted instance expansion without field-map metadata must fail");
    assert!(matches!(error, NodeError::ScriptFieldMapRequired));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x703)).is_none(),
        "failure must be atomic"
    );
}
