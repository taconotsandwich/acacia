use acacia_ecs::World;
use acacia_node::{
    NODE_FILE_FORMAT, NodeComponentRegistry, NodeData, NodeError, NodeFile, NodeHeader,
    NodeInstantiationOptions, NodeSettings, SerializedReferenceTable, TransformData2D,
    ensure_node_runtime, instantiate_node_file_with_sources,
};
use acacia_scripting_core::{
    PendingScriptFields, ScriptReferenceField, ScriptReferenceFieldRegistry,
};
use uuid::Uuid;

const SCRIPT_NAME: &str = "quest::Follow";
const ASSET_ID: Uuid = Uuid::from_u128(42);

fn node(id: Uuid, parent: Option<Uuid>, scripts: acacia_binary::Table) -> NodeData {
    NodeData {
        id,
        name: "".into(),
        order: 0,
        parent,
        dimension: Some("2d".into()),
        #[cfg(feature = "dimension-3d")]
        transform_3d: None,
        #[cfg(feature = "dimension-2d")]
        transform_2d: Some(TransformData2D::default()),
        components: acacia_binary::Table::new(),
        scripts,
        refs: SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    }
}

fn node_file(root: Uuid, child: Uuid, script_name: &str) -> NodeFile {
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "target".to_owned(),
        acacia_binary::Value::String(child.to_string()),
    );
    fields.insert(
        "asset".to_owned(),
        acacia_binary::Value::String(ASSET_ID.to_string()),
    );
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(script_name.to_owned(), acacia_binary::Value::Table(fields));
    NodeFile {
        header: NodeHeader {
            id: acacia_core::__private::fresh_uuid(),
            name: String::new(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node(root, None, scripts),
            node(child, Some(root), acacia_binary::Table::new()),
        ],
    }
}

#[test]
fn native_reference_metadata_remaps_reusable_node_targets() {
    let root = acacia_core::__private::fresh_uuid();
    let child = acacia_core::__private::fresh_uuid();
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    let mut reference_fields = ScriptReferenceFieldRegistry::new();
    reference_fields
        .register_script(SCRIPT_NAME, vec![ScriptReferenceField::direct("target")])
        .unwrap();
    world.insert_resource(reference_fields);

    let registry = world.remove_resource::<NodeComponentRegistry>().unwrap();
    let asset_id = acacia_core::AssetId::from_uuid(Uuid::from_u128(222));
    let targets = [
        (root, world.reserve_entity()),
        (child, world.reserve_entity()),
    ]
    .into_iter()
    .collect();
    let result = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &node_file(root, child, SCRIPT_NAME),
        NodeInstantiationOptions {
            asset_id: Some(asset_id),
            targets: Some(&targets),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(result.source_entities, targets);
    assert_eq!(world.alive_count(), 2);
    for entity in targets.values() {
        assert_eq!(
            world
                .get_component::<acacia_node::NodeInstanceSource>(*entity)
                .unwrap()
                .asset_id,
            Some(asset_id),
        );
    }

    let root_entity = result.source_entities[&root];
    let child_entity = result.source_entities[&child];
    let expected = world.get_entity_id(child_entity).unwrap().to_string();
    let pending = world
        .get_component::<PendingScriptFields>(root_entity)
        .unwrap();
    let fields = acacia_binary::binary_value::decode_table(&pending.scripts[SCRIPT_NAME]).unwrap();
    assert_eq!(fields["target"].as_str(), Some(expected.as_str()));
    assert_eq!(
        fields["asset"].as_str(),
        Some(ASSET_ID.to_string().as_str())
    );
}

#[test]
fn reusable_node_rejects_fields_without_a_selected_script_owner() {
    let root = acacia_core::__private::fresh_uuid();
    let child = acacia_core::__private::fresh_uuid();
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    let registry = world.remove_resource::<NodeComponentRegistry>().unwrap();

    let error = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &node_file(root, child, "missing::Script"),
        NodeInstantiationOptions::default(),
    )
    .unwrap_err();

    assert!(matches!(
        error,
        NodeError::UnclaimedScriptFields { script, .. } if script == "missing::Script"
    ));
}
