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

fn with_role(file: &mut NodeFile, node: usize, role: &str) {
    let (key, payload) = crate::stable_component_payload(
        "acacia.core.NodeRole",
        &[("role", acacia_binary::Value::String(role.into()))],
    )
    .unwrap();
    file.nodes[node].components.insert(key, payload);
}

/// A world that plays the client, and the instance whose child is the
/// server's.
fn client_world_and_instance() -> (World, NodeComponentRegistry, NodeFile) {
    let mut world = setup_world();
    world.insert_resource(crate::NodeLoadPolicy::for_client([]));
    let mut file = fixture();
    with_role(&mut file, 1, "server");
    (world, setup_registry(), file)
}

#[test]
fn the_reservation_of_a_node_the_policy_leaves_out_is_released() {
    let (mut world, registry, file) = client_world_and_instance();
    let targets = reserve(&mut world, &file);
    let root = targets[&file.nodes[0].id];
    let child = targets[&file.nodes[1].id];

    let loaded = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &file,
        NodeInstantiationOptions {
            targets: Some(&targets),
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(loaded.load.all_entities, [root]);
    assert_eq!(loaded.source_entities, [(file.nodes[0].id, root)].into_iter().collect());
    assert!(!world.is_reserved_entity(child));
    assert!(!world.is_alive(child));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn targets_still_name_every_node_of_the_source_file() {
    let (mut world, registry, file) = client_world_and_instance();
    let targets = reserve(&mut world, &file);
    let spare = world.reserve_entity();
    let root = (file.nodes[0].id, targets[&file.nodes[0].id]);
    let child = (file.nodes[1].id, targets[&file.nodes[1].id]);
    for wrong in [
        vec![root],
        vec![root, (Uuid::from_u128(99), child.1)],
        vec![root, child, (Uuid::from_u128(99), spare)],
    ] {
        let wrong: HashMap<Uuid, Entity> = wrong.into_iter().collect();
        assert!(matches!(
            instantiate_node_file_with_sources(
                &mut world,
                &registry,
                &file,
                NodeInstantiationOptions {
                    targets: Some(&wrong),
                    ..Default::default()
                }
            ),
            Err(NodeError::InvalidInstantiationTargets)
        ));
        for entity in [root.1, child.1, spare] {
            assert!(world.is_reserved_entity(entity));
        }
    }
}

/// The members of an instance are recorded before the policy takes nodes out,
/// here a member of the first instance and the whole second one.
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
#[test]
fn the_nodes_the_policy_keeps_know_the_instance_they_came_from() {
    let (mut world, registry, source) = client_world_and_instance();
    let player = Uuid::from_u128(0x20);
    let hidden = Uuid::from_u128(0x21);
    let mut file = fixture();
    with_role(&mut file, 1, "server");
    for (id, parent) in [(player, file.nodes[0].id), (hidden, file.nodes[1].id)] {
        let mut placed = crate::NodeData::general(id, "Player");
        placed.parent = Some(parent);
        placed.instance = Some("actors/player.acacia".into());
        file.nodes.push(placed);
    }
    let text = crate::save::to_toml_string(&file).unwrap();

    let loaded = load_node_with_resolver(&mut world, &registry, &text, &mut StaticResolver(source.clone())).unwrap();

    let root = world.lookup_by_id(file.nodes[0].id).unwrap();
    let player = world.lookup_by_id(player).unwrap();
    assert_eq!(loaded.all_entities, [root, player]);
    assert!(world.lookup_by_id(hidden).is_none());
    let instance = world.get_component::<NodeInstance>(player).unwrap();
    assert_eq!(instance.source_path, "actors/player.acacia");
    let member = world.get_component::<NodeInstanceSource>(player).unwrap();
    assert_eq!(member.source_node, source.nodes[0].id);
    assert_eq!(member.instance_root, player);
}

#[test]
fn an_instance_the_policy_leaves_without_a_root_is_refused() {
    let (mut world, registry, mut file) = client_world_and_instance();
    file.nodes[1].components.clear();
    with_role(&mut file, 0, "server");
    let targets = reserve(&mut world, &file);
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
        Err(NodeError::InvalidRootCount(0))
    ));
    assert!(targets.values().all(|entity| world.is_reserved_entity(*entity)));
}

#[test]
fn an_instance_with_a_conflict_of_roles_is_refused_with_its_message() {
    let (mut world, registry, mut file) = client_world_and_instance();
    with_role(&mut file, 0, "client");
    let targets = reserve(&mut world, &file);
    let error = instantiate_node_file_with_sources(
        &mut world,
        &registry,
        &file,
        NodeInstantiationOptions {
            targets: Some(&targets),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::InvalidNodeRole(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .starts_with("node 'Child' is only in the server, but node 'Root' above it is only in the client"),
        "{error}"
    );
    assert!(targets.values().all(|entity| world.is_reserved_entity(*entity)));
}
