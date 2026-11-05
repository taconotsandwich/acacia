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
    let mut references = acacia_scripting_core::ScriptReferenceFieldRegistry::new();
    references.register_script("Game.Required", vec![]).unwrap();
    references
        .register_script("Game.Dependent", vec![])
        .unwrap();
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
                assert!(
                    world
                        .get_component::<acacia_ecs::hierarchy::Parent>(entity)
                        .is_some()
                );
                assert!(!acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity,
                    ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID),
                ));
                assert!(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    entity,
                    ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID),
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
        .resolve_inbound(fixture.peer, fixture.network_id)
        .unwrap()
        .unwrap();
    let source = fixture
        .world
        .get_component::<NodeInstanceSource>(child)
        .unwrap();
    assert_eq!(
        source.asset_id,
        Some(batch.nodes()[1].source.unwrap().asset)
    );
    assert_eq!(
        source.source_node,
        batch.nodes()[1].source.unwrap().source_node
    );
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
    assert_eq!(handle.state(), acacia_loader::HandleState::Loading);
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
    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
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
        .apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &surviving,
        )
        .unwrap();
    assert_eq!(fixture.world.alive_count(), 1);
    let root = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(fixture.peer, root.entity)
        .unwrap()
        .unwrap();
    assert!(
        fixture
            .world
            .get_component::<acacia_ecs::hierarchy::Children>(root)
            .is_none()
    );
}
