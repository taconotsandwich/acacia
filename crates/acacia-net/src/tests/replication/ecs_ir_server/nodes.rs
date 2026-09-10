use super::*;
use acacia_core::AssetId;
use acacia_node::{NodeDimension, NodeInstanceSource};

fn asset_fixture() -> (Fixture, Entity, AssetId) {
    let mut fixture = fixture();
    let root = fixture.world.spawn();
    let asset = AssetId::new();
    acacia_node::ensure_node_runtime(&mut fixture.world);
    NodeInstanceSource::register(&mut fixture.world);
    for entity in [root, fixture.entity] {
        acacia_node::initialize_node(&mut fixture.world, entity, NodeDimension::General).unwrap();
        fixture.world.add_component(
            entity,
            NodeInstanceSource {
                asset_id: Some(asset),
                source_path: String::new(),
                source_node: uuid::Uuid::new_v4(),
                instance_root: root,
            },
        );
    }
    fixture.world.set_parent(fixture.entity, root);
    (fixture, root, asset)
}

#[test]
fn a_replicated_child_emits_its_unscripted_asset_root_and_initial_fields_together() {
    let (mut fixture, root, asset) = asset_fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let batches = drain_snapshot_batches(&bridge);
    assert_eq!(batches.len(), 1);
    let batch = &batches[0].1;
    assert_eq!(batch.spawns().len(), 2);
    assert_eq!(batch.scripts().len(), 1);
    let registry = fixture.world.resource::<NetworkEntityRegistry>();
    let root_id = registry.id_for(root).unwrap();
    let child_id = registry.id_for(fixture.entity).unwrap();
    assert!(batch.nodes().iter().all(|node| node
        .source
        .is_some_and(|source| source.asset == asset && source.instance_root == root_id)));
    assert_eq!(
        batch
            .nodes()
            .iter()
            .find(|node| node.entity == child_id)
            .unwrap()
            .parent,
        Some(root_id)
    );
    assert_eq!(
        decode_script_snapshot(&batch.scripts()[0])
            .unwrap()
            .entity(),
        child_id
    );
}

#[cfg(feature = "interest")]
#[test]
fn visibility_of_one_asset_member_enters_and_leaves_the_complete_instance() {
    let (mut fixture, _, _) = asset_fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();
    let mut tracker = InterestTracker::new(InterestConfig::new(10.0));
    tracker.add_client(peer);
    tracker.track_entity(fixture.entity, Vec3::ZERO);
    tracker.set_view_origin(peer, Vec3::ZERO);
    tracker.tick(&World::new());
    fixture.world.insert_resource(tracker);
    let mut initial = Vec::new();
    for (index, position) in [Vec3::ZERO, Vec3::splat(100.0), Vec3::ZERO]
        .into_iter()
        .enumerate()
    {
        let mut tracker = fixture.world.remove_resource::<InterestTracker>().unwrap();
        tracker.update_position(fixture.entity, position);
        tracker.tick(&World::new());
        fixture.world.insert_resource(tracker);
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let batches = drain_snapshot_batches(&bridge);
        assert_eq!(batches.len(), 1);
        let batch = &batches[0].1;
        if index == 1 {
            assert_eq!(batch.despawns(), initial);
        } else {
            assert_eq!(batch.spawns().len(), 2);
            assert_eq!(batch.scripts().len(), 1);
            if index == 0 {
                initial = batch.spawns().to_vec();
            } else {
                assert_eq!(batch.spawns(), initial);
            }
        }
    }
}

#[test]
fn initial_spawn_cannot_be_split_at_a_chunk_boundary() {
    let owner =
        crate::replication::EcsIrEntityOwner::new(NetworkEntityId::new(1).unwrap(), None).unwrap();
    let group = InitialSpawn {
        input_acks: Vec::new(),
        nodes: vec![(owner, None)],
        scripts: vec![(
            EcsIrScriptKey::new(owner.entity(), SCRIPT_TYPE_ID).unwrap(),
            ScriptSnapshotFingerprint::from_encoded(&[1]),
            vec![1],
        )],
    };
    let mut pending = PendingChunk::new(Default::default());
    pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 24;
    assert!(!pending.can_push(&Change::Spawn(group)));
}
