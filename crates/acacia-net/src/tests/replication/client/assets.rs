use super::*;
use crate::replication::wire::{ReplicatedNode, ReplicatedNodeSource};
use acacia_binary::Value;
use acacia_node::{NodeDimension, NodeInstanceSource};

use crate::test_node_assets as node_assets;

fn fixture(
    waiting: bool,
) -> (
    RequiredFixture,
    SnapshotBatch,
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
    let mut root = ReplicatedNode::new(root_id, NodeDimension::General);
    root.source = Some(ReplicatedNodeSource {
        asset,
        source_node: root_source,
        instance_root: root_id,
    });
    let mut child = ReplicatedNode::new(fixture.network_id, NodeDimension::General);
    child.source = Some(ReplicatedNodeSource {
        asset,
        source_node: child_source,
        instance_root: root_id,
    });
    child.parent = Some(root_id);
    let scripts = fixture.dependent_batch(1).scripts().to_vec();
    let batch = SnapshotBatch::new(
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
        Err(ClientApplyError::NodeAssetNotReady(_))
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
    let surviving = SnapshotBatch::new(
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
) -> SnapshotBatch {
    let id = |raw| NetworkEntityId::new(raw).unwrap();
    let nodes = nodes.iter().map(|(entity, source_node, instance_root, parent)| {
        let mut node = ReplicatedNode::new(id(*entity), NodeDimension::General);
        node.source = Some(ReplicatedNodeSource {
            asset,
            source_node: *source_node,
            instance_root: id(*instance_root),
        });
        node.parent = parent.map(id);
        node
    });
    let nodes = nodes.collect::<Vec<_>>();
    SnapshotBatch::new(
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
        let Err(ClientApplyError::NodeAsset(reason)) = applied else {
            panic!("{nodes:?} was not refused: {applied:?}");
        };
        assert_eq!(reason, "asset layout does not match the authoritative instance");
        assert_eq!(fixture.world.alive_count(), 0);
    }
}

/// A client with the asset of a root and its child, and of nodes in one role.
struct Roles {
    fixture: RequiredFixture,
    asset: acacia_core::AssetId,
    root: uuid::Uuid,
    child: uuid::Uuid,
    /// Only on clients, below the root.
    banner: uuid::Uuid,
    /// Only on clients with `spark` below it, below the child. It has a script.
    effect: uuid::Uuid,
    spark: uuid::Uuid,
    /// Only on servers, below the child.
    secret: uuid::Uuid,
    _handle: acacia_loader::Handle<acacia_node::NodeAsset>,
}

/// A node that a client made: its place in the asset, that of its parent, and
/// its network id.
type Made = (uuid::Uuid, Option<uuid::Uuid>, Option<u64>);

impl Roles {
    fn new() -> Self {
        let mut fixture = RequiredFixture::new();
        let mut references = acacia_script_fields::ScriptReferenceFieldRegistry::new();
        references.register_script("Game.Required", vec![]).unwrap();
        fixture.world.insert_resource(references);
        let mut file = node_assets::file();
        let [root, child] = [0, 1].map(|index| file.nodes[index].id);
        let mut add = |parent, role: Option<&str>| {
            let mut node = acacia_node::NodeData::general(uuid::Uuid::new_v4(), "Role");
            node.parent = Some(parent);
            if let Some(role) = role {
                node_assets::limit(&mut node, role);
            }
            let place = node.id;
            file.nodes.push(node);
            place
        };
        let banner = add(root, Some("client"));
        let effect = add(child, Some("client"));
        let spark = add(effect, None);
        let secret = add(child, Some("server"));
        let scripted = file.nodes.iter_mut().find(|node| node.id == effect).unwrap();
        let fields = [("LocalValue".to_owned(), Value::Integer(92))];
        scripted
            .scripts
            .insert("Game.Required".into(), Value::Table(fields.into()));
        let (asset, handle) = node_assets::install(&mut fixture.world, file, false);
        Self {
            fixture,
            asset,
            root,
            child,
            banner,
            effect,
            spark,
            secret,
            _handle: handle,
        }
    }

    fn apply(&mut self, batch: &SnapshotBatch) -> Result<(), ClientApplyError> {
        let RequiredFixture {
            world,
            catalog,
            client,
            peer,
            ..
        } = &mut self.fixture;
        client.apply_snapshot(world, *peer, catalog, batch).map(|_| ())
    }

    fn spawn(&mut self, sequence: u64, nodes: &[(u64, uuid::Uuid, u64, Option<u64>)]) {
        self.apply(&spawn_batch(sequence, self.asset, nodes)).unwrap();
    }

    fn spawn_whole(&mut self) {
        let [root, child] = [self.root, self.child];
        self.spawn(1, &[(18, root, 18, None), (19, child, 18, Some(18))]);
    }

    fn despawn(&mut self, sequence: u64, node: u64) {
        let batch = SnapshotBatch::new(
            NonZeroU64::new(sequence).unwrap(),
            Default::default(),
            vec![],
            vec![NetworkEntityId::new(node).unwrap()],
            vec![],
            vec![],
        );
        self.apply(&batch.unwrap()).unwrap();
    }

    /// The only node that was made from `place`.
    fn node(&self, place: uuid::Uuid) -> Entity {
        let world = &self.fixture.world;
        let mut nodes = world.entities().filter(|node| {
            let source = world.get_component::<NodeInstanceSource>(*node);
            source.is_some_and(|source| source.source_node == place)
        });
        let node = nodes.next().unwrap();
        assert_eq!(nodes.next(), None);
        node
    }

    /// Gives the effect the script that its asset names.
    fn attach_to_effect(&mut self) {
        let effect = self.node(self.effect);
        let world = &mut self.fixture.world;
        assert!(world.remove_component::<PendingScriptFields>(effect));
        insert_managed_script(world, effect, REQUIRED_SCRIPT_TYPE_ID, vec![0; 4], GCHandle(0x51));
        TEARDOWN_DISPATCHES.with(|count| count.set(0));
        ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(0));
        world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch()),
        });
        world.insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
    }

    /// Every node of the client.
    fn made(&self) -> Vec<Made> {
        let world = &self.fixture.world;
        let mappings = world.resource::<NetworkEntityMappings>();
        let place = |node| world.get_component::<NodeInstanceSource>(node).unwrap().source_node;
        let mut made = world
            .entities()
            .map(|node| {
                let parent = world.get_component::<acacia_ecs::hierarchy::Parent>(node);
                let id = mappings.inbound_identity(node).map(|(_, id)| id.value());
                (place(node), parent.map(|parent| place(parent.0)), id)
            })
            .collect::<Vec<_>>();
        made.sort();
        made
    }

    /// The child with this id and the nodes that only a client has below it.
    fn child_whole(&self, id: u64) -> Vec<Made> {
        vec![
            (self.child, Some(self.root), Some(id)),
            (self.effect, Some(self.child), None),
            (self.spark, Some(self.effect), None),
        ]
    }

    fn root_whole(&self) -> Vec<Made> {
        vec![(self.root, None, Some(18)), (self.banner, Some(self.root), None)]
    }
}

fn sorted(parts: &[Vec<Made>]) -> Vec<Made> {
    let mut made = parts.concat();
    made.sort();
    made
}

#[test]
fn the_nodes_of_only_the_client_come_and_go_with_the_node_they_are_below() {
    for policy in [false, true] {
        let mut roles = Roles::new();
        if policy {
            let policy = acacia_node::NodeLoadPolicy::for_client([]);
            roles.fixture.world.insert_resource(policy);
        }
        roles.spawn_whole();
        let whole = sorted(&[roles.root_whole(), roles.child_whole(19)]);
        assert_eq!(roles.made(), whole);
        let world = &roles.fixture.world;
        let instance_roots = world
            .entities()
            .map(|node| world.get_component::<NodeInstanceSource>(node).unwrap().instance_root)
            .collect::<BTreeSet<_>>();
        assert_eq!(instance_roots.len(), 1);

        roles.spawn(2, &[(20, roles.child, 20, Some(18))]);
        let both = sorted(&[roles.root_whole(), roles.child_whole(19), roles.child_whole(20)]);
        assert_eq!(roles.made(), both);
        roles.despawn(3, 19);
        assert_eq!(roles.made(), sorted(&[roles.root_whole(), roles.child_whole(20)]));
        roles.spawn(4, &[(19, roles.child, 19, Some(18))]);
        assert_eq!(roles.made(), both);

        roles.despawn(5, 20);
        roles.despawn(6, 18);
        let mut left = roles.child_whole(19);
        left[0].1 = None;
        assert_eq!(roles.made(), sorted(&[left]));
        roles.despawn(7, 19);
        assert!(roles.made().is_empty());
    }
}

#[test]
fn a_node_of_only_the_client_is_not_made_without_the_node_it_is_below() {
    let mut roles = Roles::new();
    roles.spawn(1, &[(18, roles.root, 18, None)]);
    assert_eq!(roles.made(), sorted(&[roles.root_whole()]));
}

#[test]
fn a_node_of_only_the_client_that_the_server_names_is_a_replica() {
    let mut roles = Roles::new();
    let nodes = [(18, roles.root, 18, None), (19, roles.effect, 18, Some(18))];
    roles.spawn(1, &nodes);
    let effect = vec![
        (roles.effect, Some(roles.root), Some(19)),
        (roles.spark, Some(roles.effect), None),
    ];
    assert_eq!(roles.made(), sorted(&[roles.root_whole(), effect]));
}

#[test]
fn a_node_that_the_load_policy_leaves_out_cannot_be_named() {
    let mut roles = Roles::new();
    roles
        .fixture
        .world
        .insert_resource(acacia_node::NodeLoadPolicy::for_client([]));
    let nodes = [
        (18, roles.root, 18, None),
        (19, roles.child, 18, Some(18)),
        (20, roles.secret, 18, Some(19)),
    ];
    let batch = spawn_batch(1, roles.asset, &nodes);
    let Err(ClientApplyError::NodeAsset(reason)) = roles.apply(&batch) else {
        panic!("a client does not make a node that only the server has");
    };
    assert_eq!(reason, "asset layout does not match the authoritative instance");
    assert!(roles.made().is_empty());
}

#[test]
fn an_asset_with_a_role_inside_the_other_one_is_refused() {
    for policy in [false, true] {
        let mut fixture = RequiredFixture::new();
        let mut file = node_assets::file();
        for (node, role) in file.nodes.iter_mut().zip(["client", "server"]) {
            node_assets::limit(node, role);
        }
        let root = file.nodes[0].id;
        let (asset, _handle) = node_assets::install(&mut fixture.world, file, false);
        if policy {
            fixture
                .world
                .insert_resource(acacia_node::NodeLoadPolicy::for_client([]));
        }
        let batch = spawn_batch(1, asset, &[(18, root, 18, None)]);
        let applied = fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch);
        let Err(ClientApplyError::NodeAsset(reason)) = applied else {
            panic!("no game holds the child: {applied:?}");
        };
        assert!(reason.contains("so no game would hold 'Child'"), "{reason}");
        assert_eq!(fixture.world.alive_count(), 0);
    }
}

#[test]
fn a_failed_batch_leaves_no_node_of_only_the_client_behind() {
    let mut roles = Roles::new();
    let invalid = [(18, roles.root, 18, Some(99)), (19, roles.child, 18, Some(18))];
    let invalid = spawn_batch(1, roles.asset, &invalid);
    assert!(roles.apply(&invalid).is_err());
    assert_eq!(roles.fixture.world.alive_count(), 0);

    roles.spawn_whole();
    assert_eq!(roles.made(), sorted(&[roles.root_whole(), roles.child_whole(19)]));
}

#[test]
fn a_client_that_loses_its_server_keeps_no_node_of_an_instance() {
    let clear: [fn(&mut RequiredFixture) -> usize; 2] = [
        |fixture| fixture.client.clear_peer(&mut fixture.world, fixture.peer).unwrap(),
        |fixture| fixture.client.reset(&mut fixture.world).unwrap(),
    ];
    for clear in clear {
        let mut roles = Roles::new();
        let own = roles.fixture.world.spawn();
        roles.spawn_whole();
        roles.attach_to_effect();
        assert_eq!(clear(&mut roles.fixture), 2);
        assert_eq!(roles.fixture.world.entities().collect::<Vec<_>>(), [own]);
        let store = roles.fixture.world.resource::<ManagedScriptStore>();
        assert_eq!(store.iter().count(), 0);
    }
}

/// Only what was made with a replica goes with it.
#[test]
fn what_a_game_puts_below_a_replica_outlives_it() {
    let mut roles = Roles::new();
    roles.spawn_whole();
    let world = &mut roles.fixture.world;
    let replica = |world: &World, id| {
        let mappings = world.resource::<NetworkEntityMappings>();
        mappings
            .resolve(roles.fixture.peer, NetworkEntityId::new(id).unwrap())
            .unwrap()
    };
    let child = replica(world, 19);
    let plain = world.spawn();
    let below = world.spawn();
    world.set_parent(plain, child);
    let source = world
        .get_component::<NodeInstanceSource>(child)
        .map(|source| NodeInstanceSource {
            instance_root: source.instance_root,
            source_node: uuid::Uuid::new_v4(),
            asset_id: source.asset_id,
            source_path: String::new(),
        });
    world.add_component(below, source.unwrap());
    world.set_parent(below, plain);
    let placed = world.spawn();
    let source = NodeInstanceSource {
        instance_root: placed,
        source_node: uuid::Uuid::new_v4(),
        asset_id: None,
        source_path: String::new(),
    };
    world.add_component(placed, source);
    world.set_parent(placed, child);
    roles.despawn(2, 19);
    let world = &roles.fixture.world;
    assert!([plain, below, placed].iter().all(|entity| world.is_alive(*entity)));
    assert_eq!(world.alive_count(), 5);
}

#[test]
fn the_scripts_of_a_node_of_only_the_client_end_with_it() {
    let epoch = |roles: &Roles| roles.fixture.world.resource::<ScriptStorageEpoch>().get();
    let scripts = |roles: &Roles| roles.fixture.world.resource::<ManagedScriptStore>().iter().count();
    for attached in [false, true] {
        let mut roles = Roles::new();
        roles.spawn_whole();
        if attached {
            roles.attach_to_effect();
        }
        assert_eq!(scripts(&roles), usize::from(attached));
        let before = epoch(&roles);
        roles.despawn(2, 19);
        assert_eq!(scripts(&roles), 0);
        assert!(epoch(&roles) > before);
        if attached {
            // The end of the child and of the two nodes below it, and that of the script.
            ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
            TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 4));
        }
    }
}

#[test]
fn a_node_of_only_the_client_ends_before_the_node_it_is_below() {
    let mut roles = Roles::new();
    roles.spawn_whole();
    let ended = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&ended);
    roles.fixture.world.register_despawn_observer(move |world, entity| {
        let source = world.get_component::<NodeInstanceSource>(entity).unwrap();
        seen.lock().unwrap().push(source.source_node);
    });
    roles.despawn(2, 19);
    assert_eq!(*ended.lock().unwrap(), [roles.spark, roles.effect, roles.child]);
}

/// A script that ends can take other nodes with it.
#[test]
fn a_node_of_only_the_client_can_go_before_the_node_it_is_below() {
    let mut roles = Roles::new();
    roles.spawn_whole();
    let [effect, spark] = [roles.effect, roles.spark].map(|place| roles.node(place));
    let took_the_other = AtomicBool::new(false);
    roles.fixture.world.register_despawn_observer(move |world, entity| {
        for (gone, other) in [(spark, effect), (effect, spark)] {
            if entity == gone && !took_the_other.swap(true, Ordering::SeqCst) {
                assert!(world.despawn(other));
            }
        }
    });
    roles.despawn(2, 19);
    assert_eq!(roles.made(), sorted(&[roles.root_whole()]));
}
