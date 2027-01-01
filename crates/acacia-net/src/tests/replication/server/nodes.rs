use super::*;
use acacia_core::AssetId;
use acacia_core::engine::ToScript;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_node::{NodeDimension, NodeInstanceSource, NodeRole};

use crate::replication::NetworkEntityOwner;
use crate::replication::wire::{ReplicatedNode, ReplicatedNodeSource, encode_replication_message};
use crate::test_node_assets::role;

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
    let mut server = ServerReplication::new();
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
    let mut server = ServerReplication::new();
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
    let mut server = ServerReplication::new();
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
            pose.position().to_script(),
            pose.rotation(),
            pose.scale().to_script(),
        )))
    );
}

#[test]
fn initial_spawn_cannot_be_split_at_a_chunk_boundary() {
    let owner = crate::replication::NetworkEntityOwner::new(NetworkEntityId::new(1).unwrap(), None).unwrap();
    let group = InitialSpawn {
        input_acks: Vec::new(),
        nodes: vec![(owner, None)],
        scripts: vec![(
            NetworkScriptKey::new(owner.entity(), SCRIPT_TYPE_ID).unwrap(),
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
    server: ServerReplication,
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
            server: ServerReplication::new(),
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

    /// A node of the instance of `root`, or the root of a new one, at a place of
    /// the asset that no other node has.
    fn spawn(&mut self, root: Option<Entity>) -> Entity {
        let world = &mut self.fixture.world;
        let node = world.spawn();
        acacia_node::initialize_node(world, node, NodeDimension::General).unwrap();
        world.add_component(
            node,
            NodeInstanceSource {
                asset_id: Some(self.asset),
                source_path: String::new(),
                source_node: uuid::Uuid::new_v4(),
                instance_root: root.unwrap_or(node),
            },
        );
        node
    }

    fn join(&mut self, parent: Entity) -> Entity {
        let node = self.spawn(Some(self.root));
        self.fixture.world.set_parent(node, parent);
        node
    }

    /// Puts `node` and the nodes below it in one role.
    fn limit(&mut self, node: Entity, name: &str) {
        self.fixture.world.add_component(node, role(name));
    }

    /// Which of `nodes` have a network id.
    fn named<const N: usize>(&self, nodes: [Entity; N]) -> [bool; N] {
        let ids = self.fixture.world.resource::<NetworkEntityRegistry>();
        nodes.map(|node| ids.id_for(node).is_some())
    }

    fn emit(&mut self, ready: &[ConnectionId]) -> ServerEmission {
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

    /// `node` as it is sent in the instance of `instance`.
    fn node(&self, node: Entity, instance: Entity, parent: Option<Entity>) -> SentNode {
        (node, instance, self.place(node), parent)
    }

    fn below_root(&self, node: Entity, instance: Entity) -> SentNode {
        self.node(node, instance, Some(self.root))
    }

    fn sent_root(&self) -> SentNode {
        self.node(self.root, self.root, None)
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
    let mut store = instance.fixture.world.resource_mut::<ManagedScriptStore>();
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

#[test]
fn a_node_below_another_instance_and_the_nodes_below_it_are_sent_apart_from_their_root() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let below = instance.join(child);
    instance.emit(&[EARLY]);
    instance.sent();

    let between = instance.spawn(None);
    attach_health(&mut instance.fixture, between);
    instance.fixture.world.set_parent(between, root);
    instance.fixture.world.set_parent(child, between);
    let emission = instance.emit(&[EARLY, LATE]);
    assert!(emission.terminal_failures().is_empty());
    let mut sent = instance.sent();
    assert_eq!(sent.remove(&EARLY).unwrap(), [instance.below_root(between, between)]);
    let whole = sorted(vec![
        instance.sent_root(),
        instance.below_root(between, between),
        instance.node(child, child, Some(between)),
        instance.node(below, below, Some(child)),
    ]);
    assert_eq!(sorted(sent.remove(&LATE).unwrap()), whole);
}

#[test]
fn a_node_without_a_parent_is_sent_with_a_root_without_one() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    instance.fixture.world.remove_parent(child);
    instance.emit(&[EARLY]);
    let whole = sorted(vec![instance.sent_root(), instance.node(child, root, None)]);
    assert_eq!(sorted(instance.sent().remove(&EARLY).unwrap()), whole);
}

#[test]
fn two_instances_with_their_roots_below_a_node_of_the_other_are_sent_in_parts() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let other = instance.spawn(None);
    let held = instance.spawn(Some(other));
    attach_health(&mut instance.fixture, held);
    let world = &mut instance.fixture.world;
    world.remove_parent(child);
    world.set_parent(root, held);
    world.set_parent(other, child);
    let emission = instance.emit(&[EARLY]);
    assert!(emission.terminal_failures().is_empty());
    let parts = sorted(vec![
        instance.node(root, root, Some(held)),
        instance.node(child, child, None),
        instance.node(other, other, Some(child)),
        instance.node(held, held, None),
    ]);
    assert_eq!(sorted(instance.sent().remove(&EARLY).unwrap()), parts);
}

/// `World::set_parent` refuses a cycle, but the component can be written.
#[test]
fn a_hierarchy_with_a_cycle_fails_only_the_client_that_lacks_it() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    instance.emit(&[EARLY]);
    instance.sent();

    instance.fixture.world.add_component(root, Parent(child));
    let apart = instance.spawn(None);
    attach_health(&mut instance.fixture, apart);
    for _ in 0..2 {
        let emission = instance.emit(&[EARLY, LATE]);
        let [failure] = emission.terminal_failures() else {
            panic!("one client fails: {emission:?}");
        };
        assert_eq!(failure.peer(), LATE);
        assert!(matches!(failure.error(), ServerReplicationError::InvalidNodeHierarchy));
        assert!(emission.journal_covered());
    }
    let mut sent = instance.sent();
    assert_eq!(sent.remove(&EARLY).unwrap(), [instance.node(apart, apart, None)]);
    assert!(sent.is_empty());
}

#[test]
fn the_nodes_that_outlive_their_root_stay_and_are_each_an_instance_of_their_own() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let below = instance.join(child);
    instance.emit(&[EARLY]);
    instance.sent();
    let ids = |instance: &Instance, nodes: &[Entity]| {
        let registry = instance.fixture.world.resource::<NetworkEntityRegistry>();
        nodes
            .iter()
            .map(|node| registry.id_for(*node).unwrap())
            .collect::<Vec<_>>()
    };
    let root_id = ids(&instance, &[root]);
    let left_ids = ids(&instance, &[child, below]);

    instance.fixture.world.remove_parent(child);
    instance.emit(&[EARLY]);
    assert!(instance.sent().is_empty());
    assert!(instance.fixture.world.despawn(root));
    instance.emit(&[EARLY]);
    let batches = drain_snapshot_batches(&instance.bridge);
    let [(peer, batch)] = &batches[..] else {
        panic!("one client is sent one batch: {batches:?}");
    };
    assert_eq!(*peer, EARLY);
    assert_eq!((batch.despawns(), batch.spawns()), (&root_id[..], &[][..]));
    assert_eq!(ids(&instance, &[child, below]), left_ids);

    instance.emit(&[EARLY, LATE]);
    let mut sent = instance.sent();
    let left = sorted(vec![
        instance.node(child, child, None),
        instance.node(below, below, Some(child)),
    ]);
    assert_eq!(sorted(sent.remove(&LATE).unwrap()), left);
    assert!(sent.is_empty());

    let mut store = instance.fixture.world.resource_mut::<ManagedScriptStore>();
    store.remove_entity(child);
    instance.emit(&[EARLY, LATE]);
    let mut despawned = drain_snapshot_batches(&instance.bridge)
        .into_iter()
        .map(|(peer, batch)| (peer, batch.despawns().to_vec()))
        .collect::<HashMap<_, _>>();
    for peer in [EARLY, LATE] {
        assert_eq!(despawned.remove(&peer).unwrap(), left_ids);
    }
}

#[test]
fn the_nodes_of_one_role_are_not_sent_with_their_instance() {
    for role in ["server", "client"] {
        let mut instance = Instance::new();
        let Instance { root, child, .. } = instance;
        let limited = instance.join(root);
        let below = instance.join(limited);
        let beside = instance.join(child);
        attach_health(&mut instance.fixture, below);
        instance.limit(limited, role);
        let whole = sorted(vec![
            instance.sent_root(),
            instance.below_root(child, root),
            instance.node(beside, root, Some(child)),
        ]);
        for (ready, joined) in [(&[EARLY][..], EARLY), (&[EARLY, LATE][..], LATE)] {
            let emission = instance.emit(ready);
            assert!(emission.terminal_failures().is_empty());
            let mut sent = instance.sent();
            assert_eq!(sorted(sent.remove(&joined).unwrap()), whole);
            assert!(sent.is_empty());
        }
        let named = instance.named([root, child, beside, limited, below]);
        assert_eq!(named, [true, true, true, false, false]);
    }
}

#[test]
fn a_script_on_a_node_of_one_role_does_not_replicate_its_instance() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let below = instance.join(child);
    attach_health(&mut instance.fixture, below);
    instance.limit(child, "server");
    instance.emit(&[EARLY]);
    assert!(instance.sent().is_empty());
    assert_eq!(instance.named([root, child, below]), [false; 3]);

    attach_health(&mut instance.fixture, root);
    instance.emit(&[EARLY]);
    assert_eq!(instance.sent().remove(&EARLY).unwrap(), [instance.sent_root()]);
    assert_eq!(instance.named([root, child, below]), [true, false, false]);
}

#[test]
fn an_instance_with_a_root_of_one_role_has_only_the_nodes_that_left_the_root() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let kept = instance.join(root);
    instance.limit(root, "server");
    instance.emit(&[EARLY]);
    assert!(instance.sent().is_empty());

    instance.fixture.world.remove_parent(child);
    let emission = instance.emit(&[EARLY]);
    assert!(emission.terminal_failures().is_empty());
    assert_eq!(
        instance.sent().remove(&EARLY).unwrap(),
        [instance.node(child, child, None)]
    );
    assert_eq!(instance.named([root, child, kept]), [false, true, false]);
}

/// `World::set_parent` refuses a cycle, but the components can be written.
#[test]
fn the_nodes_of_a_cycle_have_the_roles_on_it() {
    let mut instance = Instance::new();
    let Instance { root, child, .. } = instance;
    let below = instance.join(child);
    let apart = instance.spawn(None);
    attach_health(&mut instance.fixture, apart);
    let world = &mut instance.fixture.world;
    world.add_component(root, Parent(below));
    world.add_component(below, Children([root].into_iter().collect()));
    instance.limit(below, "server");
    instance.emit(&[EARLY]);
    assert_eq!(
        instance.sent().remove(&EARLY).unwrap(),
        [instance.node(apart, apart, None)]
    );

    instance.fixture.world.remove_component::<NodeRole>(below);
    instance.emit(&[]);
    assert_eq!(instance.named([root, child, below]), [true; 3]);
}

/// The message is built from the hierarchy, so it is not one that the server
/// could have changed.
#[test]
fn an_instance_for_both_roles_is_sent_whole_in_one_message() {
    for role in [None, Some("any")] {
        let mut instance = Instance::new();
        let Instance { root, child, asset, .. } = instance;
        if let Some(role) = role {
            instance.limit(root, role);
            instance.limit(child, role);
        }
        instance.emit(&[EARLY]);
        let mut bytes = vec![0; instance.bridge.next_outbound_len().unwrap().unwrap()];
        let lease = instance.bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        instance.bridge.complete_outbound(lease.id, true).unwrap();
        assert_eq!(instance.bridge.next_outbound_len().unwrap(), None);

        let ids = instance.fixture.world.resource::<NetworkEntityRegistry>();
        let [root_id, child_id] = [root, child].map(|node| ids.id_for(node).unwrap());
        let mut nodes = [(root, root_id, None), (child, child_id, Some(root_id))].map(|(node, id, parent)| {
            let mut sent = ReplicatedNode::new(id, NodeDimension::General);
            sent.parent = parent;
            sent.source = Some(ReplicatedNodeSource {
                asset,
                source_node: instance.place(node),
                instance_root: root_id,
            });
            sent
        });
        nodes.sort_by_key(|node| node.entity);
        let Ok(ReplicationMessage::Snapshot(sent)) = decode_replication_message(&bytes) else {
            panic!("the server sends a snapshot");
        };
        assert_eq!(
            snapshot_keys(&instance.fixture.catalog, &sent),
            [NetworkScriptKey::new(child_id, SCRIPT_TYPE_ID).unwrap()]
        );
        let entities = nodes.map(|node| node.entity);
        let expected = SnapshotBatch::new(
            NonZeroU64::MIN,
            sent.time(),
            entities.to_vec(),
            Vec::new(),
            Vec::new(),
            sent.scripts().to_vec(),
        )
        .unwrap()
        .with_nodes(nodes.to_vec())
        .unwrap()
        .with_owners(entities.map(|id| NetworkEntityOwner::new(id, None).unwrap()).to_vec())
        .unwrap();
        let expected = encode_replication_message(&ReplicationMessage::Snapshot(expected)).unwrap();
        assert_eq!(bytes, expected);
    }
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
