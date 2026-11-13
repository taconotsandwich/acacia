#[cfg(feature = "scripting")]
use acacia_scripting_core::field_map::DYNAMIC_TAG_AGGREGATE;

use super::test_support::*;
use super::*;

#[cfg(feature = "scripting")]
#[test]
fn save_rejects_live_store_entries_without_authoritative_metadata() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);
    let script_type_id = ScriptTypeId(0xBAD5_7000);
    insert_managed_script(
        &mut world,
        entity,
        script_type_id,
        vec![1, 2, 3, 4],
        DynamicScriptFields::default(),
    );

    let error = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Missing metadata",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ScriptStorage { .. }));
    assert!(error.to_string().contains("type registry is absent"));

    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "MissingMap".to_string(),
        1,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 4, 4, 4);
    world.insert_resource(script_types);
    let error = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Missing field map",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ScriptStorage { .. }));
    assert!(error.to_string().contains("field map is absent"));
}

#[cfg(feature = "scripting")]
#[test]
fn save_rejects_unencodable_pending_scripts_without_reference_tables() {
    for case in [
        "missing-layout",
        "mismatched-size",
        "invalid-utf8",
        "invalid-toml",
    ] {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);
        let mut pending = PendingScriptFields::default();

        match case {
            "missing-layout" => {
                pending.insert_materialized("Game.Pending".to_string(), Vec::new());
            }
            "mismatched-size" => {
                let type_id = 0xBAD5_7100;
                let entry = canonical_field_blob(FieldBlobEntry {
                    network_schema_id: 0,
                    type_id,
                    layout_fingerprint: 0,
                    blob_size: 4,
                    blob_alignment: 4,
                    fields: vec![FieldEntry {
                        former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: 0,
                        ecs_offset: 0,
                        name: "Value".to_string(),
                    }],
                    dynamic_fields: vec![],
                    default_blob: vec![0; 4],
                    dynamic_defaults: vec![],
                });
                let mut field_map = FieldMapResource::from_entries(vec![entry]);
                field_map.register_name("Game.Pending".to_string(), type_id);
                world.insert_resource(field_map);
                pending.insert_materialized("Game.Pending".to_string(), vec![1, 2, 3]);
            }
            "invalid-utf8" => {
                pending.insert_authored_fields("Game.Pending".to_string(), vec![0xff]);
            }
            "invalid-toml" => {
                pending.insert_authored_fields(
                    "Game.Pending".to_string(),
                    b"Value = [not valid".to_vec(),
                );
            }
            _ => unreachable!(),
        }
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let error = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Pending failure",
            &[entity],
        )
        .unwrap_err();
        assert!(
            matches!(error, NodeError::ScriptStorage { .. }),
            "{case}: {error}"
        );
    }
}

#[cfg(feature = "scripting")]
#[test]
fn save_rejects_invalid_pending_dynamic_payload_without_reference_table() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);
    let pending_type_id = 0xBAD5_7200;
    let carrier_type_id = ScriptTypeId(0xBAD5_7201);
    let pending_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: pending_type_id,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Label".to_string(),
            element_layout: vec![],
            key_layout: vec![],
            value_layout: vec![],
        }],
        default_blob: vec![],
        dynamic_defaults: vec![],
    });
    let carrier_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: carrier_type_id.0,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![],
        default_blob: vec![],
        dynamic_defaults: vec![],
    });
    let carrier_fingerprint = carrier_entry.layout_fingerprint;
    let mut field_map = FieldMapResource::from_entries(vec![pending_entry, carrier_entry]);
    field_map.register_name("Game.Pending".to_string(), pending_type_id);
    field_map.register_name("Game.Carrier".to_string(), carrier_type_id.0);
    world.insert_resource(field_map);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        carrier_type_id,
        "Game.Carrier".to_string(),
        carrier_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(carrier_type_id, 0, 1, 0);
    world.insert_resource(script_types);

    let mut dynamic = DynamicScriptFields::default();
    dynamic.set(
        pending_type_id,
        "Label".to_string(),
        DynamicFieldValue::binary(vec![1, 2, 3]),
    );
    insert_managed_script(&mut world, entity, carrier_type_id, Vec::new(), dynamic);
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("Game.Pending".to_string(), Vec::new());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    let error = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Pending dynamic failure",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ScriptStorage { .. }));
    assert!(
        error
            .to_string()
            .contains("does not match its authoritative layout")
    );
}

#[cfg(feature = "scripting")]
#[test]
fn save_rejects_fixed_fields_that_cannot_be_encoded() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);
    let script_type_id = ScriptTypeId(0xBAD5_7001);
    let field_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: script_type_id.0,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Target".to_string(),
        }],
        dynamic_fields: vec![],
        default_blob: vec![0; 8],
        dynamic_defaults: vec![],
    });
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "InvalidReferenceOwner".to_string(),
        field_entry.layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 8, 8, 8);
    world.insert_resource(script_types);
    let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
    field_map.register_name("InvalidReferenceOwner".to_string(), script_type_id.0);
    world.insert_resource(field_map);
    insert_managed_script(
        &mut world,
        entity,
        script_type_id,
        u64::MAX.to_le_bytes().to_vec(),
        DynamicScriptFields::default(),
    );

    let error = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Invalid fixed field",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ScriptStorage { .. }));
    assert!(
        error
            .to_string()
            .contains("fixed field \"Target\" could not be encoded")
    );
}

#[cfg(feature = "scripting")]
#[test]
fn save_active_aggregate_and_list_keep_unknowns_at_live_values_only() {
    let fields = vec![
        DynamicFieldEntry {
            replication: Default::default(),
            value_tag: DYNAMIC_TAG_AGGREGATE,
            value_layout: aggregate_layout("Id"),
            ..dynamic_field(DynamicFieldKind::Scalar, "Profile")
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            element_layout: aggregate_layout("Id"),
            ..dynamic_field(DynamicFieldKind::List, "Items")
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            element_layout: aggregate_layout("Id"),
            ..dynamic_field(DynamicFieldKind::List, "Removed")
        },
    ];
    let live = acacia_binary::Table::from_iter([
        ("Profile".to_string(), aggregate_value("Id", 20)),
        (
            "Items".to_string(),
            acacia_binary::Value::Array(vec![aggregate_value("Id", 2)]),
        ),
    ]);
    let authored = acacia_binary::Table::from_iter([
        (
            "Profile".to_string(),
            aggregate_value_with_unknown("Id", 10, "profile"),
        ),
        (
            "Items".to_string(),
            acacia_binary::Value::Array(vec![
                aggregate_value_with_unknown("Id", 1, "first"),
                aggregate_value_with_unknown("Id", 99, "discarded"),
            ]),
        ),
        (
            "Removed".to_string(),
            acacia_binary::Value::Array(vec![aggregate_value_with_unknown("Id", 7, "discarded")]),
        ),
    ]);

    let script = save_active_dynamic_script(fields, live, authored);
    assert_eq!(script["Profile"]["Id"].as_integer(), Some(20));
    assert_eq!(
        script["Profile"]["Future"]["Label"].as_str(),
        Some("profile")
    );
    let items = script["Items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["Id"].as_integer(), Some(2));
    assert_eq!(items[0]["Future"]["Label"].as_str(), Some("first"));
    assert!(!script.contains_key("Removed"));
}

#[cfg(feature = "scripting")]
#[test]
fn save_active_dictionary_and_set_match_unknowns_by_live_identity() {
    let fields = vec![
        DynamicFieldEntry {
            replication: Default::default(),
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_AGGREGATE,
            value_layout: aggregate_layout("Amount"),
            ..dynamic_field(DynamicFieldKind::Dictionary, "Map")
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            element_layout: aggregate_layout("Id"),
            ..dynamic_field(DynamicFieldKind::Set, "Set")
        },
    ];
    let live = acacia_binary::Table::from_iter([
        (
            "Map".to_string(),
            acacia_binary::Value::Array(vec![
                dictionary_row(2, aggregate_value("Amount", 200)),
                dictionary_row(1, aggregate_value("Amount", 100)),
                dictionary_row(4, aggregate_value("Amount", 400)),
            ]),
        ),
        (
            "Set".to_string(),
            acacia_binary::Value::Array(vec![
                aggregate_value("Id", 2),
                aggregate_value("Id", 1),
                aggregate_value("Id", 4),
            ]),
        ),
    ]);
    let mut row_one = dictionary_row(1, aggregate_value_with_unknown("Amount", 10, "value-one"));
    row_one.as_table_mut().unwrap().insert(
        "FutureRow".to_string(),
        acacia_binary::Value::String("row-one".to_string()),
    );
    let mut row_two = dictionary_row(2, aggregate_value_with_unknown("Amount", 20, "value-two"));
    row_two.as_table_mut().unwrap().insert(
        "FutureRow".to_string(),
        acacia_binary::Value::String("row-two".to_string()),
    );
    let authored = acacia_binary::Table::from_iter([
        (
            "Map".to_string(),
            acacia_binary::Value::Array(vec![
                row_one,
                row_two,
                dictionary_row(3, aggregate_value_with_unknown("Amount", 30, "discarded")),
            ]),
        ),
        (
            "Set".to_string(),
            acacia_binary::Value::Array(vec![
                aggregate_value_with_unknown("Id", 1, "set-one"),
                aggregate_value_with_unknown("Id", 2, "set-two"),
                aggregate_value_with_unknown("Id", 3, "discarded"),
            ]),
        ),
    ]);

    let script = save_active_dynamic_script(fields, live, authored);
    let rows = script["Map"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row_one = rows
        .iter()
        .find(|row| row["Key"].as_integer() == Some(1))
        .unwrap();
    let row_two = rows
        .iter()
        .find(|row| row["Key"].as_integer() == Some(2))
        .unwrap();
    let row_four = rows
        .iter()
        .find(|row| row["Key"].as_integer() == Some(4))
        .unwrap();
    assert_eq!(row_one["Value"]["Amount"].as_integer(), Some(100));
    assert_eq!(
        row_one["Value"]["Future"]["Label"].as_str(),
        Some("value-one")
    );
    assert_eq!(row_one["FutureRow"].as_str(), Some("row-one"));
    assert_eq!(row_two["Value"]["Amount"].as_integer(), Some(200));
    assert_eq!(
        row_two["Value"]["Future"]["Label"].as_str(),
        Some("value-two")
    );
    assert_eq!(row_two["FutureRow"].as_str(), Some("row-two"));
    assert!(row_four["Value"].get("Future").is_none());

    let set = script["Set"].as_array().unwrap();
    assert_eq!(set.len(), 3);
    let set_one = set
        .iter()
        .find(|value| value["Id"].as_integer() == Some(1))
        .unwrap();
    let set_two = set
        .iter()
        .find(|value| value["Id"].as_integer() == Some(2))
        .unwrap();
    let set_four = set
        .iter()
        .find(|value| value["Id"].as_integer() == Some(4))
        .unwrap();
    assert_eq!(set_one["Future"]["Label"].as_str(), Some("set-one"));
    assert_eq!(set_two["Future"]["Label"].as_str(), Some("set-two"));
    assert!(set_four.get("Future").is_none());
}

#[cfg(feature = "scripting")]
#[test]
fn save_materialized_clone_before_reattach_decodes_fixed_and_dynamic_fields() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);

    let type_id = 0xC10E_u64;
    let field_entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "speed".to_string(),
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
        ScriptTypeId(type_id),
        "EnemyAI".to_string(),
        field_entry.layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(ScriptTypeId(type_id), 4, 4, 4);
    world.insert_resource(script_types);
    let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
    field_map.register_name("EnemyAI".to_string(), type_id);
    world.insert_resource(field_map);

    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("EnemyAI".to_string(), 2.5f32.to_le_bytes().to_vec());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    let mut dynamic = DynamicScriptFields::default();
    let mut label = 5i32.to_le_bytes().to_vec();
    label.extend_from_slice(b"brute");
    dynamic.set(
        type_id,
        "label".to_string(),
        DynamicFieldValue::binary(label),
    );
    insert_managed_script(
        &mut world,
        entity,
        ScriptTypeId(type_id),
        2.5f32.to_le_bytes().to_vec(),
        dynamic,
    );
    acacia_scripting_core::managed_component::set_enabled(
        &mut world,
        entity,
        ScriptTypeId(type_id),
        false,
    )
    .unwrap();
    let store = world.resource_mut::<ManagedScriptStore>();
    store.neutralize(entity, ScriptTypeId(type_id));

    let tree = save_node(&world, &registry, Uuid::new_v4(), "Clone", &[entity]).unwrap();
    let script = tree.nodes[0].scripts["EnemyAI"].as_table().unwrap();
    assert_eq!(script["speed"].as_float(), Some(2.5));
    assert_eq!(script["label"].as_str(), Some("brute"));
    assert!(!crate::file::component_table_enabled(script));
}
