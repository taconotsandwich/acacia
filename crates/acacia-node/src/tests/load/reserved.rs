use crate::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;

fn fixture() -> NodeFile {
    parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Reserved instance"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "Child"
parent = "00000000-0000-0000-0000-000000000010"
dimension = "general"
"#
    ))
    .unwrap()
}

fn reserve(world: &mut World, file: &NodeFile) -> HashMap<Uuid, Entity> {
    file.nodes
        .iter()
        .map(|node| (node.id, world.reserve_entity()))
        .collect()
}

#[test]
fn reserved_instance_preserves_identities_hierarchy_and_source_mapping() {
    let mut world = setup_world();
    let registry = setup_registry();
    let file = fixture();
    let targets = reserve(&mut world, &file);
    let loaded = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &file,
        NodeInstantiationOptions {
            asset_id: Some(AssetId::from_uuid(Uuid::from_u128(1000))),
            source_path: Some("actors/player.acacia"),
            targets: Some(&targets),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(loaded.source_entities, targets);
    assert_eq!(world.alive_count(), 2);
    let root = targets[&file.nodes[0].id];
    let child = targets[&file.nodes[1].id];
    assert_eq!(loaded.load.root_entities, [root]);
    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
    for node in &file.nodes {
        let entity = targets[&node.id];
        assert!(!world.is_reserved_entity(entity));
        assert_eq!(
            world.get_component::<Name>(entity).unwrap().as_str(),
            node.name.as_ref()
        );
        let source = world.get_component::<NodeInstanceSource>(entity).unwrap();
        assert_eq!(source.asset_id, Some(AssetId::from_uuid(Uuid::from_u128(1000))));
        assert_eq!(source.source_node, node.id);
        assert_eq!(source.instance_root, root);
        assert_eq!(source.source_path, "actors/player.acacia");
        assert_ne!(world.get_entity_id(entity), Some(node.id));
    }
}

#[test]
fn invalid_target_maps_do_not_materialize_or_retire_caller_entities() {
    let mut world = setup_world();
    let registry = setup_registry();
    let file = fixture();
    let targets = reserve(&mut world, &file);
    let root = targets[&file.nodes[0].id];
    let child = targets[&file.nodes[1].id];
    let invalid = [
        [(file.nodes[0].id, root)].into_iter().collect(),
        [(file.nodes[0].id, root), (file.nodes[1].id, root)]
            .into_iter()
            .collect(),
        [(file.nodes[0].id, root), (Uuid::from_u128(99), child)]
            .into_iter()
            .collect(),
    ];
    for targets in invalid {
        assert!(matches!(
            instantiate_node_file_with_sources(
                &mut world,
                &registry,
                &file,
                NodeInstantiationOptions {
                    targets: Some(&targets),
                    ..Default::default()
                }
            ),
            Err(NodeError::InvalidInstantiationTargets)
        ));
        assert!(world.is_reserved_entity(root));
        assert!(world.is_reserved_entity(child));
        assert_eq!(world.alive_count(), 2);
    }
    world.flush_reserved_entity(child);
    assert!(matches!(
        instantiate_node_file_with_sources(&mut world, &registry, &file,
            NodeInstantiationOptions { targets: Some(&targets), ..Default::default() }),
        Err(NodeError::InvalidInstantiationTarget(entity)) if entity == child
    ));
    assert!(world.is_reserved_entity(root));
    assert!(world.is_alive(child));
}

#[test]
fn cancelled_reservations_are_rejected_before_materialization() {
    let mut world = setup_world();
    let registry = setup_registry();
    let file = fixture();
    let targets = reserve(&mut world, &file);
    let child = targets[&file.nodes[1].id];
    assert!(world.release_reserved_entity_shared(child));
    assert!(!world.is_reserved_entity(child));
    assert!(matches!(
        instantiate_node_file_with_sources(&mut world, &registry, &file,
            NodeInstantiationOptions { targets: Some(&targets), ..Default::default() }),
        Err(NodeError::InvalidInstantiationTarget(entity)) if entity == child
    ));
    assert!(world.is_reserved_entity(targets[&file.nodes[0].id]));
}

#[test]
fn failed_component_load_retires_the_whole_reserved_instance() {
    let mut world = setup_world();
    let registry = setup_registry();
    let mut file = fixture();
    file.nodes[1].components.insert(
        "missing://component".into(),
        acacia_binary::Value::Table(Default::default()),
    );
    let targets = reserve(&mut world, &file);
    let result = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &file,
        NodeInstantiationOptions {
            targets: Some(&targets),
            ..Default::default()
        },
    );
    assert!(result.is_err());
    assert_eq!(world.alive_count(), 0);
    assert!(targets.values().all(|entity| !world.is_alive(*entity)));
}

#[test]
fn packed_asset_identity_survives_recursive_cloning_without_a_source_path() {
    let mut world = setup_world();
    let registry = setup_registry();
    let file = fixture();
    let asset_id = AssetId::from_uuid(Uuid::from_u128(2000));
    let loaded = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &file,
        NodeInstantiationOptions {
            asset_id: Some(asset_id),
            ..Default::default()
        },
    )
    .unwrap();
    let root = loaded.load.root_entities[0];
    let cloned = world.clone_entity_recursive(root, None).unwrap();
    for entity in [cloned, world.get_component::<Children>(cloned).unwrap().0[0]] {
        let source = world.get_component::<NodeInstanceSource>(entity).unwrap();
        assert_eq!(source.asset_id, Some(asset_id));
        assert_eq!(source.instance_root, cloned);
        assert!(source.source_path.is_empty());
    }
    assert_eq!(world.alive_count(), 4);
}
