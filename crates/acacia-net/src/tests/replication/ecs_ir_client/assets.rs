use super::*;
use crate::replication::ecs_ir_wire::{EcsIrNode, EcsIrNodeSource};
use acacia_binary::Value;
use acacia_node::{NodeDimension, NodeInstanceSource};

use crate::test_node_assets as node_assets;

fn fixture(
    waiting: bool,
) -> (
    RequiredFixture,
    EcsIrSnapshotBatch,
    acacia_loader::Handle<acacia_node::NodeAsset>,
) {
    let mut fixture = RequiredFixture::new();
    let mut references = acacia_script_fields::ScriptReferenceFieldRegistry::new();
    references.register_script("Game.Required", vec![]).unwrap();
    references.register_script("Game.Dependent", vec![]).unwrap();
    fixture.world.insert_resource(references);
    let mut file = node_assets::file();
    let root_source = file.nodes[0].id;
    let child_source = file.nodes[1].id;
    file.nodes[1].scripts.insert(
        "Game.Required".into(),
        Value::Table(
            [
                ("LocalValue".into(), Value::Integer(92)),
                ("LocalName".into(), Value::String("asset-private".into())),
            ]
            .into_iter()
            .collect(),
        ),
    );
    acacia_node::set_component_table_enabled(
        file.nodes[1]
            .scripts
            .get_mut("Game.Required")
            .unwrap()
            .as_table_mut()
            .unwrap(),
        false,
    );
    file.nodes[1].scripts.insert(
        "Game.Dependent".into(),
        Value::Table([("Health".into(), Value::Integer(5))].into_iter().collect()),
    );
    let (asset, handle) = node_assets::install(&mut fixture.world, file, waiting);
    let root_id = NetworkEntityId::new(18).unwrap();
    let mut root = EcsIrNode::new(root_id, NodeDimension::General);
    root.source = Some(EcsIrNodeSource {
        asset,
        source_node: root_source,
        instance_root: root_id,
    });
    let mut child = EcsIrNode::new(fixture.network_id, NodeDimension::General);
    child.source = Some(EcsIrNodeSource {
        asset,
        source_node: child_source,
        instance_root: root_id,
    });
    child.parent = Some(root_id);
    let scripts = fixture.dependent_batch(1).scripts().to_vec();
    let batch = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![root_id, fixture.network_id],
        vec![],
        vec![],
        scripts,
    )
    .unwrap()
    .with_nodes(vec![root, child])
    .unwrap();
    (fixture, batch, handle)
}

#[test]
fn client_materializes_asset_hierarchy_and_private_defaults_before_hooks() {
    let (mut fixture, batch, _handle) = fixture(false);
    let observed = Arc::new(AtomicBool::new(false));
    let hook_observed = Arc::clone(&observed);
    fixture.world.on_add(
        ComponentTypeId::of::<PendingScriptFields>(),
        ComponentHook {
            label: "hydrated_fields",
            callback: Arc::new(move |world, entity| {
                assert_eq!(
                    managed_fixed_fields(world, entity, DEPENDENT_SCRIPT_TYPE_ID),
                    77_i32.to_le_bytes()
                );
                assert_eq!(
                    managed_fixed_fields(world, entity, REQUIRED_SCRIPT_TYPE_ID),
                    92_i32.to_le_bytes()
                );
                assert!(world.get_component::<acacia_ecs::hierarchy::Parent>(entity).is_some());
                assert!(!acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity,
                    ScriptTypeId::from_raw_unchecked(REQUIRED_SCRIPT_TYPE_ID),
                ));
                assert!(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity,
                    ScriptTypeId::from_raw_unchecked(DEPENDENT_SCRIPT_TYPE_ID),
                ));
                hook_observed.store(true, Ordering::SeqCst);
            }),
        },
    );
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    assert!(observed.load(Ordering::SeqCst));
    assert_eq!(fixture.world.alive_count(), 2);
    let child = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let source = fixture.world.get_component::<NodeInstanceSource>(child).unwrap();
    assert_eq!(source.asset_id, Some(batch.nodes()[1].source.unwrap().asset));
    assert_eq!(source.source_node, batch.nodes()[1].source.unwrap().source_node);
    assert_ne!(source.instance_root, child);
    drop(source);
    let store = fixture.world.resource::<ManagedScriptStore>();
    assert_eq!(
        store
            .dynamic_fields(child)
            .unwrap()
            .get(REQUIRED_SCRIPT_TYPE_ID, "LocalName")
            .unwrap()
            .bytes,
        string_payload("asset-private")
    );
}

#[test]
fn failed_asset_transaction_releases_entities_and_can_retry_the_same_sequence() {
    let (mut fixture, batch, _handle) = fixture(false);
    let observed = Arc::new(AtomicBool::new(false));
    let hook_observed = Arc::clone(&observed);
    fixture.world.on_add(
        ComponentTypeId::of::<PendingScriptFields>(),
        ComponentHook {
            label: "unpublished",
            callback: Arc::new(move |_, _| {
                hook_observed.store(true, Ordering::SeqCst);
            }),
        },
    );
    let mut nodes = batch.nodes().to_vec();
    nodes[0].parent = Some(NetworkEntityId::new(99).unwrap());
    let invalid = batch.clone().with_nodes(nodes).unwrap();
    assert!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &invalid)
            .is_err()
    );
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    assert!(!observed.load(Ordering::SeqCst));
    assert!(
        fixture
            .world
            .get_resource::<acacia_node::NodeComponentRegistry>()
            .is_some()
    );
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .pairs(fixture.peer)
            .is_empty()
    );
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    assert_eq!(fixture.world.alive_count(), 2);
    assert!(observed.load(Ordering::SeqCst));
}

#[test]
fn loading_asset_defers_the_snapshot_without_consuming_its_sequence() {
    let (mut fixture, batch, handle) = fixture(true);
    assert_eq!(handle.state(), acacia_core::AssetState::Loading);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch),
        Err(EcsIrClientApplyError::NodeAssetNotReady(_))
    ));
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    fixture
        .world
        .resource::<acacia_loader::AssetServer>()
        .process_dependencies();
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    assert_eq!(fixture.world.alive_count(), 2);
}

#[test]
fn late_join_does_not_recreate_an_authored_child_removed_by_the_server() {
    let (mut fixture, batch, _handle) = fixture(false);
    let root = batch.nodes()[0];
    let surviving = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![root.entity],
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_nodes(vec![root])
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &surviving)
        .unwrap();
    assert_eq!(fixture.world.alive_count(), 1);
    let root = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, root.entity)
        .unwrap();
    assert!(
        fixture
            .world
            .get_component::<acacia_ecs::hierarchy::Children>(root)
            .is_none()
    );
}

/// The nodes `(id, place in the asset, root of the instance, parent)`.
fn spawn_batch(
    sequence: u64,
    asset: acacia_core::AssetId,
    nodes: &[(u64, uuid::Uuid, u64, Option<u64>)],
) -> EcsIrSnapshotBatch {
    let id = |raw| NetworkEntityId::new(raw).unwrap();
    let nodes = nodes.iter().map(|(entity, source_node, instance_root, parent)| {
        let mut node = EcsIrNode::new(id(*entity), NodeDimension::General);
        node.source = Some(EcsIrNodeSource {
            asset,
            source_node: *source_node,
            instance_root: id(*instance_root),
        });
        node.parent = parent.map(id);
        node
    });
    let nodes = nodes.collect::<Vec<_>>();
    EcsIrSnapshotBatch::new(
        NonZeroU64::new(sequence).unwrap(),
        Default::default(),
        nodes.iter().map(|node| node.entity).collect(),
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_nodes(nodes)
    .unwrap()
}

#[test]
fn a_node_that_joined_a_running_instance_is_made_from_its_place_in_the_asset() {
    let mut fixture = RequiredFixture::new();
    let mut file = node_assets::file();
    let [root, child] = [0, 1].map(|index| file.nodes[index].id);
    let mut below = file.nodes[1].clone();
    below.id = uuid::Uuid::new_v4();
    below.parent = Some(child);
    file.nodes.push(below);
    let (asset, _handle) = node_assets::install(&mut fixture.world, file, false);
    let whole = spawn_batch(1, asset, &[(18, root, 18, None), (19, child, 18, Some(18))]);
    let joined = spawn_batch(2, asset, &[(20, child, 20, Some(18))]);
    for batch in [whole, joined] {
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
    }
    assert_eq!(fixture.world.alive_count(), 3);
    let [root, first, second] = [18, 19, 20].map(|id| {
        let mappings = fixture.world.resource::<NetworkEntityMappings>();
        mappings
            .resolve(fixture.peer, NetworkEntityId::new(id).unwrap())
            .unwrap()
    });
    for (node, instance_root) in [(first, root), (second, second)] {
        let source = fixture.world.get_component::<NodeInstanceSource>(node).unwrap();
        assert_eq!((source.source_node, source.instance_root), (child, instance_root));
        let parent = fixture.world.get_component::<acacia_ecs::hierarchy::Parent>(node);
        assert_eq!(parent.unwrap().0, root);
    }
}

#[test]
fn an_instance_that_its_asset_cannot_hold_is_refused() {
    let mut fixture = RequiredFixture::new();
    let mut file = node_assets::file();
    let [root, child] = [0, 1].map(|index| file.nodes[index].id);
    let mut sibling = file.nodes[1].clone();
    sibling.id = uuid::Uuid::new_v4();
    let sibling_id = sibling.id;
    file.nodes.push(sibling);
    let (asset, _handle) = node_assets::install(&mut fixture.world, file, false);
    let unknown = uuid::Uuid::new_v4();
    let refused = [
        vec![(18, unknown, 18, None)],
        vec![(18, root, 18, None), (19, unknown, 18, Some(18))],
        vec![(18, root, 19, Some(19)), (19, child, 19, None)],
        vec![(18, child, 18, None), (19, sibling_id, 18, Some(18))],
    ];
    for nodes in refused {
        let batch = spawn_batch(1, asset, &nodes);
        let applied = fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch);
        let Err(EcsIrClientApplyError::NodeAsset(reason)) = applied else {
            panic!("{nodes:?} was not refused: {applied:?}");
        };
        assert_eq!(reason, "asset layout does not match the authoritative instance");
        assert_eq!(fixture.world.alive_count(), 0);
    }
}
