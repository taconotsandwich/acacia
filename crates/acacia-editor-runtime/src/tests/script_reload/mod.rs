use super::*;
use acacia_node::{NodeData, NodeHeader, NodeSettings, SerializedReferenceTable, set_component_table_enabled};
use uuid::Uuid;

#[test]
fn reload_stages_disabled_scripts_and_preserves_their_enabled_state() {
    let mut world = World::new();
    let entity = world.spawn();
    let node_id = world.assign_id(entity);
    PendingScriptFields::register(&mut world);
    let mut existing = PendingScriptFields::default();
    existing.insert_authored_fields(
        "Game.Existing".to_string(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from_iter([(
            "Value".to_string(),
            acacia_binary::Value::Integer(1),
        )]))
        .unwrap(),
    );
    world.add_component(entity, existing);

    let mut fields = acacia_binary::Table::from_iter([("Value".to_string(), acacia_binary::Value::Integer(7))]);
    set_component_table_enabled(&mut fields, false);
    let snapshot = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Reload".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Entity".into(),
            order: 0,
            parent: None,
            dimension: None,
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::from_iter([
                ("Game.Disabled".to_string(), acacia_binary::Value::Table(fields)),
                (
                    "game::Native".to_string(),
                    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                        "count".to_string(),
                        acacia_binary::Value::Integer(42),
                    )])),
                ),
            ]),
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    assert_eq!(stage_reload_pending_script_fields(&mut world, &snapshot).unwrap(), 1);
    let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
    assert_eq!(pending.is_enabled("Game.Disabled"), Some(false));
    assert!(pending.scripts.contains_key("Game.Existing"));
    assert!(!pending.scripts.contains_key("game::Native"));
    let staged_fields = acacia_binary::binary_value::decode_table(&pending.scripts["Game.Disabled"]).unwrap();
    assert_eq!(
        staged_fields.get("Value").and_then(acacia_binary::Value::as_integer),
        Some(7)
    );
    assert!(!staged_fields.contains_key(acacia_node::COMPONENT_METADATA_TABLE));
}

#[test]
fn reload_snapshot_entities_collects_identified_world_entities() {
    let mut world = World::new();
    let identified = world.spawn();
    world.assign_id(identified);
    let _unidentified = world.spawn();

    assert_eq!(reload_snapshot_entities(&world, &[]), vec![identified]);
    assert_eq!(reload_snapshot_entities(&world, &[identified]), vec![identified]);
}
