#[cfg(feature = "managed-scripting")]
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

#[cfg(feature = "managed-scripting")]
#[test]
fn missing_reference_types_are_rejected_before_spawning() {
    let source_file = missing_type_node_file();

    let mut preview_world = setup_world();
    preview_world.insert_resource(missing_type_reference_field_map());
    let mut preview = source_file.clone();
    let preview_error =
        prepare_reference_tables(&preview_world, &setup_registry(), &mut preview.nodes)
            .unwrap_err();
    assert!(matches!(
        preview_error,
        NodeError::ReferenceTable { ref message, .. }
            if message.contains("RID 2")
                && message.contains("unknown concrete type ID 0x000000000000beef")
    ));

    let source = to_toml_string(&source_file).unwrap();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let error = load_node(&mut world, &setup_registry(), &source).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());

    #[cfg(feature = "node-references")]
    {
        let packed = crate::binary::write_binary(&source_file).unwrap();
        let unpacked = crate::binary::read_binary(&packed).unwrap();
        let mut packed_world = setup_world();
        packed_world.insert_resource(missing_type_reference_field_map());
        let packed_error = load_node_file(&mut packed_world, &setup_registry(), &unpacked).unwrap_err();
        assert!(matches!(packed_error, NodeError::ReferenceTable { .. }));
        assert!(packed_world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "managed-scripting")]
#[test]
fn reusable_instantiation_rejects_missing_reference_types_before_spawning() {
    let source = missing_type_node_file();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());

    let error = instantiate_node_file(&mut world, &setup_registry(), &source, None).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "managed-scripting")]
#[test]
fn reference_validation_keeps_other_failures_transactional() {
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
                alloc::collections::BTreeMap::new(),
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

#[cfg(feature = "managed-scripting")]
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

#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
struct StaticResolver(NodeFile);
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
impl crate::node_instance::NodeInstanceResolver for StaticResolver {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

#[cfg(feature = "dimension-3d")]
fn health_component(hp: i64, max_hp: i64) -> acacia_binary::Value {
    let mut health = acacia_binary::Table::new();
    health.insert("hp".to_string(), acacia_binary::Value::Integer(hp));
    health.insert("max_hp".to_string(), acacia_binary::Value::Integer(max_hp));
    let mut comps = acacia_binary::Table::new();
    comps.insert("Health".to_string(), acacia_binary::Value::Table(health));
    acacia_binary::Value::Table(comps)
}

#[cfg(feature = "dimension-3d")]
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
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x501),
            name: "Grunt".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: Some(TransformData3D::default()),
            #[cfg(feature = "dimension-2d")]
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
format_version = {NODE_FORMAT}

[[node]]
id = "{instance_id}"
name = "EnemyInstance"
dimension = "3d"
instance = "node_asset://enemy"

[node.transform_3d]
position = [10.0, 0.0, -5.0]

[node.overrides]
schema = {OVERRIDE_SCHEMA}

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

#[cfg(all(feature = "scripting", feature = "dimension-3d"))]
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
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x701),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: Some(TransformData3D::default()),
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: source_scripts,
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };
    let world_toml = &*format!(r#"
[node_file]
id = "00000000-0000-0000-0000-000000000702"
name = "world"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000703"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides]
schema = {OVERRIDE_SCHEMA}

[node.overrides.scripts."Game.Script"]
NewValue = 2
"#);

    let error = load_node_with_resolver(
        &mut world,
        &registry,
        world_toml,
        &mut StaticResolver(source),
    )
    .expect_err("scripted instance expansion without selected host metadata must fail");
    assert!(matches!(
        error,
        NodeError::UnclaimedScriptFields { ref script, .. } if script == "Game.Script"
    ));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x703)).is_none(),
        "failure must be atomic"
    );
}
