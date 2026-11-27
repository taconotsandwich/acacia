use super::test_support::*;
use super::*;

#[test]
fn save_scripts_from_active_managed_script_store() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();

    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);

    let script_type_id = ScriptTypeId(0xA11CE);
    let field_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: script_type_id.0,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "New.Speed".to_string(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "label".to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    });
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "EnemyAI".to_string(),
        field_entry.layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 4, 4, 4);
    world.insert_resource(script_types);

    let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
    field_map.register_name("EnemyAI".to_string(), script_type_id.0);
    world.insert_resource(field_map);

    let speed = 2.5f32.to_le_bytes();
    let mut dynamic_fields = DynamicScriptFields::default();
    let mut label = Vec::new();
    label.extend_from_slice(&5i32.to_le_bytes());
    label.extend_from_slice(b"brute");
    dynamic_fields.set(
        script_type_id.0,
        "label".to_string(),
        DynamicFieldValue::binary(label),
    );
    insert_managed_script(
        &mut world,
        entity,
        script_type_id,
        speed.to_vec(),
        dynamic_fields,
    );
    acacia_scripting_core::managed_component::set_enabled(
        &mut world,
        entity,
        script_type_id,
        false,
    )
    .unwrap();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "EnemyAI".to_string(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from_iter([(
            "Unknown".to_string(),
            acacia_binary::Value::String("preserved".to_string()),
        )]))
        .unwrap(),
    );
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    let tree = save_node(&world, &registry, Uuid::new_v4(), "ScriptBlob", &[entity]).unwrap();

    let script = tree.nodes[0]
        .scripts
        .get("EnemyAI")
        .and_then(acacia_binary::Value::as_table)
        .expect("active script blob should save as a script table");
    assert_eq!(
        script
            .get("New.Speed")
            .and_then(acacia_binary::Value::as_float),
        Some(2.5)
    );
    assert_eq!(
        script.get("Unknown").and_then(acacia_binary::Value::as_str),
        Some("preserved")
    );
    assert_eq!(
        script.get("label").and_then(acacia_binary::Value::as_str),
        Some("brute")
    );
    assert!(!acacia_node::file::component_table_enabled(script));
}
