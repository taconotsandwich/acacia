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
    assert!(batch.nodes().iter().all(|node| {
        node.source
            .is_some_and(|source| source.asset == asset && source.instance_root == root_id)
    }));
    assert_eq!(
        batch
            .nodes()
            .iter()
            .find(|node| node.entity == child_id)
            .unwrap()
            .parent,
        Some(root_id)
    );
    let script = decode_script_snapshot(&fixture.catalog, &batch.scripts()[0]).unwrap();
    assert_eq!(script.entity(), child_id);
}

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
    for (index, position) in [Vec3::ZERO, Vec3::splat(100.0), Vec3::ZERO].into_iter().enumerate() {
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

/// A parent outside the replicated graph flattens the initial pose into
/// world space. The world pose a parent flipped on y leaves replicates
/// with its own rotation and flips, not as an x flip and a half turn.
#[cfg(feature = "dimension-2d")]
#[test]
fn a_child_of_an_unreplicated_parent_flipped_on_y_replicates_its_world_pose() {
    use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    use glam::Vec2;
    let mut fixture = fixture();
    acacia_node::ensure_node_runtime(&mut fixture.world);
    let parent = fixture.world.spawn();
    for entity in [parent, fixture.entity] {
        acacia_node::initialize_node(&mut fixture.world, entity, NodeDimension::D2).unwrap();
    }
    fixture.world.add_component(
        parent,
        Transform2D::identity()
            .with_local_position(Vec2::new(4.0, 2.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vec2::new(1.0, -1.0)),
    );
    fixture.world.add_component(
        fixture.entity,
        Transform2D::identity()
            .with_local_position(Vec2::new(1.0, 0.0))
            .with_local_rotation(0.25)
            .with_local_scale(Vec2::ONE),
    );
    fixture.world.set_parent(fixture.entity, parent);
    fixture.world.propagate_transforms_2d();
    let pose = *fixture.world.get_component::<WorldTransform2D>(fixture.entity).unwrap();
    assert!(pose.scale().x > 0.0 && pose.scale().y < 0.0, "{pose:?}");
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
    let id = fixture
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(fixture.entity)
        .unwrap();
    let node = batches[0].1.nodes().iter().find(|node| node.entity == id).unwrap();
    assert_eq!(node.parent, None);
    assert_eq!(
        node.local_pose,
        Some(SpawnPlacement::D2(acacia_core::NodePose2D::new(
            pose.position(),
            pose.rotation(),
            pose.scale(),
        )))
    );
}

#[test]
fn initial_spawn_cannot_be_split_at_a_chunk_boundary() {
    let owner = crate::replication::EcsIrEntityOwner::new(NetworkEntityId::new(1).unwrap(), None).unwrap();
    let group = InitialSpawn {
        input_acks: Vec::new(),
        nodes: vec![(owner, None)],
        scripts: vec![(
            EcsIrScriptKey::new(owner.entity(), SCRIPT_TYPE_ID).unwrap(),
            SentScript::new(1, 1, None),
            vec![1],
        )],
    };
    let mut pending = PendingChunk::new(Default::default());
    pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 24;
    assert!(!pending.can_push(&Change::Spawn(group)));
}

/// A server, and an instance of a scripted child under a root without scripts.
struct Instance {
    fixture: Fixture,
    root: Entity,
    child: Entity,
    asset: AssetId,
    server: EcsIrServerReplication,
    bridge: ReplicationBridgeSession,
}

/// A node as a client gets it: itself, its instance, its place there, its parent.
type SentNode = (Entity, Entity, uuid::Uuid, Option<Entity>);

const EARLY: ConnectionId = ConnectionId(7);
const LATE: ConnectionId = ConnectionId(8);

impl Instance {
    fn new() -> Self {
        let (fixture, root, asset) = asset_fixture();
        Self {
            child: fixture.entity,
            fixture,
            root,
            asset,
            server: EcsIrServerReplication::new(),
            bridge: bridge_with(&[EARLY, LATE]),
        }
    }

    fn place(&self, node: Entity) -> uuid::Uuid {
        let source = self.fixture.world.get_component::<NodeInstanceSource>(node);
        source.unwrap().source_node
    }

    fn copy(&mut self, node: Entity) -> Entity {
        let root = self.root;
        self.fixture.world.clone_entity_recursive(node, Some(root)).unwrap()
    }

    /// A node at a place of the asset that no other node has.
    fn join(&mut self, parent: Entity) -> Entity {
        let world = &mut self.fixture.world;
        let node = world.spawn();
        acacia_node::initialize_node(world, node, NodeDimension::General).unwrap();
        world.add_component(
            node,
            NodeInstanceSource {
                asset_id: Some(self.asset),
                source_path: String::new(),
                source_node: uuid::Uuid::new_v4(),
                instance_root: self.root,
            },
        );
        world.set_parent(node, parent);
        node
    }

    fn emit(&mut self, ready: &[ConnectionId]) -> EcsIrServerEmission {
        let Fixture { world, catalog, .. } = &mut self.fixture;
        self.server
            .emit(world, catalog, ready, &self.bridge, &ScriptMutationBatch::default())
            .unwrap()
    }

    /// The nodes that each client was sent since the last call.
    fn sent(&self) -> HashMap<ConnectionId, Vec<SentNode>> {
        let ids = self.fixture.world.resource::<NetworkEntityRegistry>();
        let entity = |id| ids.local_entity(id).unwrap();
        let mut sent = HashMap::<_, Vec<_>>::new();
        for (peer, batch) in drain_snapshot_batches(&self.bridge) {
            let nodes = batch.nodes().iter().map(|node| {
                let source = node.source.unwrap();
                assert_eq!(source.asset, self.asset);
                let parent = node.parent.map(entity);
                (
                    entity(node.entity),
                    entity(source.instance_root),
                    source.source_node,
                    parent,
                )
            });
            sent.entry(peer).or_default().extend(nodes);
        }
        sent
    }

    /// `node` below the root, sent in the instance of `instance`.
    fn below_root(&self, node: Entity, instance: Entity) -> SentNode {
        (node, instance, self.place(node), Some(self.root))
    }

    fn sent_root(&self) -> SentNode {
        (self.root, self.root, self.place(self.root), None)
    }
}

fn sorted(mut nodes: Vec<SentNode>) -> Vec<SentNode> {
    nodes.sort();
    nodes
}

#[test]
fn a_copy_of_a_node_is_sent_as_an_instance_of_its_own() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    instance.emit(&[EARLY]);
    let whole = sorted(vec![instance.sent_root(), instance.below_root(child, root)]);
    assert_eq!(sorted(instance.sent().remove(&EARLY).unwrap()), whole);

    let copy = instance.copy(child);
    assert_eq!(instance.place(copy), instance.place(child));
    let emission = instance.emit(&[EARLY, LATE]);
    assert!(emission.terminal_failures().is_empty());
    let mut sent = instance.sent();
    let alone = instance.below_root(copy, copy);
    assert_eq!(sent.remove(&EARLY).unwrap(), [alone]);
    let late = sent.remove(&LATE).unwrap();
    assert_eq!(late.last(), Some(&alone));
    assert_eq!(sorted(late), sorted([whole, vec![alone]].concat()));
}

#[test]
fn a_copy_has_the_place_of_a_node_that_is_gone() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let copy = instance.copy(child);
    instance.emit(&[EARLY]);
    instance.sent();

    assert!(instance.fixture.world.despawn(child));
    let store = instance.fixture.world.resource_mut::<ManagedScriptStore>();
    store.remove_entity(child);
    attach_health(&mut instance.fixture, copy);
    instance.emit(&[EARLY, LATE]);
    let mut sent = instance.sent();
    assert!(sent.remove(&EARLY).unwrap().is_empty());
    let whole = sorted(vec![instance.sent_root(), instance.below_root(copy, root)]);
    assert_eq!(sorted(sent.remove(&LATE).unwrap()), whole);
}

#[test]
fn a_node_that_joins_an_instance_is_sent_with_it_to_a_client_without_it() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    instance.emit(&[EARLY]);
    instance.sent();

    let joined = instance.join(root);
    instance.emit(&[EARLY, LATE]);
    let mut sent = instance.sent();
    assert_eq!(sent.remove(&EARLY).unwrap(), [instance.below_root(joined, joined)]);
    let whole = sorted(vec![
        instance.sent_root(),
        instance.below_root(child, root),
        instance.below_root(joined, root),
    ]);
    assert_eq!(sorted(sent.remove(&LATE).unwrap()), whole);
}

/// A client makes the nodes of an instance together. So it cannot be given one
/// that has a node of its own between two others.
#[test]
fn an_instance_around_another_node_fails_only_the_client_that_lacks_both() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    instance.emit(&[EARLY]);
    instance.sent();

    let between = instance.join(root);
    let source = instance.fixture.world.get_component_mut::<NodeInstanceSource>(between);
    source.unwrap().instance_root = between;
    attach_health(&mut instance.fixture, between);
    instance.fixture.world.set_parent(child, between);
    for _ in 0..2 {
        let emission = instance.emit(&[EARLY, LATE]);
        let [failure] = emission.terminal_failures() else {
            panic!("one client fails: {emission:?}");
        };
        assert_eq!(failure.peer(), LATE);
        assert!(matches!(failure.error(), EcsIrServerError::InvalidNodeHierarchy));
        assert!(emission.journal_covered());
    }
    let mut sent = instance.sent();
    assert_eq!(sent.remove(&EARLY).unwrap(), [instance.below_root(between, between)]);
    assert!(sent.is_empty());
}

fn attach_health(fixture: &mut Fixture, entity: Entity) {
    let slot = ScriptSlot::new(GCHandle(99), entity_bits(entity), CallbackMask::NONE);
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID),
            ManagedScriptEntry::new(slot, vec![0; 4]),
            4,
        )
        .unwrap();
}
