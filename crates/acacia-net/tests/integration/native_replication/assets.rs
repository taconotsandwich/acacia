use super::*;
use acacia_binary::Value;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ecs::hierarchy::Parent;
use acacia_net::interest::plugin::net_interest_update;
use acacia_net::interest::{InterestConfig, InterestTracker, NetworkInterest, NetworkVisibility};
use acacia_node::{NodeData, NodeDimension, NodeFile, NodeInstanceSource, NodeLoadPolicy};
use glam::Vec3;

#[path = "../../../src/tests/node_assets.rs"]
mod node_assets;

#[test]
fn asset_spawns_preserve_authored_fields_and_hierarchy_before_native_awake() {
    for mixed in [false, true] {
        let mut source = Fixture::new(mixed);
        let mut target = Fixture::new(mixed);
        target
            .world
            .insert_resource(target.registry.script_reference_fields().unwrap());
        let mut file = node_assets::file();
        let name = source.registry.iter().next().unwrap().name().to_string();
        file.nodes[1].scripts.insert(
            name,
            Value::Table(
                [
                    ("local_label".into(), Value::String("asset-private".into())),
                    ("health".into(), Value::Integer(5)),
                ]
                .into_iter()
                .collect(),
            ),
        );
        if mixed {
            file.nodes[1].scripts.insert(
                "Game.Health".into(),
                Value::Table([("Health".into(), Value::Integer(9))].into_iter().collect()),
            );
            target
                .world
                .resource_mut::<acacia_script_fields::ScriptReferenceFieldRegistry>()
                .register_script("Game.Health", vec![])
                .unwrap();
        }
        let root_source = file.nodes[0].id;
        let child_source = file.nodes[1].id;
        let (asset, _handle) = node_assets::install(&mut target.world, file, false);
        let root = acacia_node::create_node(&mut source.world, NodeDimension::General);
        let child = source.spawn(120, mixed);
        acacia_node::initialize_node(&mut source.world, child, NodeDimension::General).unwrap();
        source.world.set_parent(child, root);
        NodeInstanceSource::register(&mut source.world);
        for (entity, source_node) in [(root, root_source), (child, child_source)] {
            source.world.add_component(
                entity,
                NodeInstanceSource {
                    asset_id: Some(asset),
                    source_path: String::new(),
                    source_node,
                    instance_root: root,
                },
            );
        }
        let bridge = bridge();
        let mut server = ServerReplication::new();
        emit(&mut server, &mut source, &bridge);
        let batch = take_batch(&bridge);
        assert_eq!(batch.spawns().len(), 2);
        let registry = source.world.resource::<NetworkEntityRegistry>();
        let root_id = registry.id_for(root).unwrap();
        let child_id = registry.id_for(child).unwrap();
        drop(registry);
        let mut client = ClientReplication::default();
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &batch)
            .unwrap();
        let replica = target.replica(child_id);
        assert_eq!(
            target.world.get_component::<Parent>(replica).unwrap().0,
            target.replica(root_id)
        );
        assert_eq!(target.read(replica).health, 120);
        assert_eq!(target.read(replica).local_label, "asset-private");
        target.activate();
        assert_eq!(target.read(replica).awake_health, 120);
        if mixed {
            assert_eq!(
                target
                    .world
                    .resource::<ManagedScriptStore>()
                    .get(replica, MANAGED)
                    .unwrap()
                    .fixed_fields(),
                &150i32.to_le_bytes()
            );
        }
        assert_eq!(client.clear_peer(&mut target.world, PEER).unwrap(), 2);
        assert_eq!(target.world.alive_count(), 0);
    }
}

#[test]
fn rust_can_spawn_a_loaded_asset_and_assign_its_owner_in_one_callback() {
    use acacia_net::authority::NetworkOwner;
    use acacia_net::replication::{NetworkScriptCommands, NetworkScriptExt};
    use acacia_script_host::ctx::ScriptSeams;
    use acacia_script_host::{access::EventAccessRegistry, access::ResourceAccessRegistry};
    use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
    let mut source = Fixture::new(false);
    source
        .world
        .insert_resource(source.registry.script_reference_fields().unwrap());
    source.world.insert_resource(bridge());
    source.world.insert_resource(NetworkScriptCommands::default());
    let mut file = node_assets::file();
    file.nodes[0].scripts.insert(
        source.registry.iter().next().unwrap().name().to_string(),
        Value::Table([("health".into(), Value::Integer(90))].into_iter().collect()),
    );
    let (asset_id, _handle) = node_assets::install(&mut source.world, file, false);
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<NetworkScriptCommands>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
        .with_assets(acacia_script_host::ctx::AssetSeam::local());
    let caller = source.world.spawn();
    let mut scope = DeferredWorldScope::enter(&mut source.world);
    let root = {
        let mut ctx = acacia_script_host::engine::new_script_ctx(
            caller,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(scope.world()),
            &seams,
        );
        let asset = acacia_script_host::ctx::Assets::load(
            &ctx,
            acacia_core::AssetRef::<acacia_script_host::ctx::NodeAsset>::new(asset_id),
        )
        .unwrap();
        let root =
            acacia_script_host::ctx::World::spawn(&mut ctx, &asset, acacia_script_host::ctx::SpawnOptions::default())
                .unwrap();
        assert!(ctx.network_identity(root).is_none());
        ctx.set_network_owner(root, Some(PEER)).unwrap();
        root
    };
    assert!(scope.world().is_reserved_entity(root));
    scope.commit();
    assert_eq!(
        flush_core_commands(&mut source.world),
        acacia_scripting_core::StatusCode::Ok
    );
    assert_eq!(source.world.get_component::<NetworkOwner>(root).unwrap().0, PEER);
    source.activate();
    let bridge = bridge();
    emit(&mut ServerReplication::new(), &mut source, &bridge);
    let batch = take_batch(&bridge);
    let root_id = source.world.resource::<NetworkEntityRegistry>().id_for(root).unwrap();
    assert_eq!(batch.spawns().len(), 2);
    assert!(
        batch
            .owners()
            .iter()
            .any(|owner| owner.entity() == root_id && owner.owner() == Some(PEER))
    );
}

/// A server with an instance of a scripted child under a root, and a client
/// that can load its asset, where the child has a field that is not replicated.
struct Shared {
    source: Fixture,
    target: Fixture,
    root: Entity,
    child: Entity,
    _asset: acacia_loader::Handle<acacia_node::NodeAsset>,
}

fn shared_instance() -> Shared {
    shared_instance_with(|_| {})
}

/// [`shared_instance`], where the client's asset has what `edit` puts into it.
fn shared_instance_with(edit: impl FnOnce(&mut NodeFile)) -> Shared {
    let mut source = Fixture::new(false);
    let mut target = Fixture::new(false);
    target
        .world
        .insert_resource(target.registry.script_reference_fields().unwrap());
    let mut file = node_assets::file();
    file.nodes[1].scripts.insert(
        source.registry.iter().next().unwrap().name().to_string(),
        Value::Table(
            [("local_label".into(), Value::String("asset-private".into()))]
                .into_iter()
                .collect(),
        ),
    );
    let places = [0, 1].map(|index| file.nodes[index].id);
    let root = acacia_node::create_node(&mut source.world, NodeDimension::General);
    let child = source.spawn(120, false);
    acacia_node::initialize_node(&mut source.world, child, NodeDimension::General).unwrap();
    source.world.set_parent(child, root);
    NodeInstanceSource::register(&mut source.world);
    edit(&mut file);
    let (asset, handle) = node_assets::install(&mut target.world, file, false);
    for (entity, source_node) in [root, child].into_iter().zip(places) {
        source.world.add_component(
            entity,
            NodeInstanceSource {
                asset_id: Some(asset),
                source_path: String::new(),
                source_node,
                instance_root: root,
            },
        );
    }
    Shared {
        source,
        target,
        root,
        child,
        _asset: handle,
    }
}

fn receive(bridge: &ReplicationBridgeSession, client: &mut ClientReplication, target: &mut Fixture) {
    while bridge.next_outbound_len().unwrap().is_some() {
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &take_batch(bridge))
            .unwrap();
    }
}

#[test]
fn a_copy_of_a_node_reaches_a_client_that_has_the_instance_and_one_that_joins() {
    let Shared {
        mut source,
        mut target,
        root,
        child,
        _asset,
    } = shared_instance();
    let bridge = bridge();
    let mut server = ServerReplication::new();
    let mut client = ClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    receive(&bridge, &mut client, &mut target);
    assert_eq!(target.world.alive_count(), 2);

    let copy = source.world.clone_entity_recursive(child, Some(root)).unwrap();
    let state = source.read(copy);
    source.write(copy, Player { health: 77, ..state });
    let assert_same = |source: &Fixture, target: &Fixture| {
        let [root, child, copy] = [root, child, copy].map(|entity| {
            let registry = source.world.resource::<NetworkEntityRegistry>();
            target.replica(registry.id_for(entity).unwrap())
        });
        assert_eq!(target.world.alive_count(), 3);
        for (node, health) in [(child, 120), (copy, 77)] {
            assert_eq!(target.world.get_component::<Parent>(node).unwrap().0, root);
            assert_eq!(target.read(node).health, health);
            assert_eq!(target.read(node).local_label, "asset-private");
        }
    };
    emit(&mut server, &mut source, &bridge);
    receive(&bridge, &mut client, &mut target);
    assert_same(&source, &target);

    assert_eq!(client.clear_peer(&mut target.world, PEER).unwrap(), 3);
    emit(&mut ServerReplication::new(), &mut source, &bridge);
    receive(&bridge, &mut ClientReplication::default(), &mut target);
    assert_same(&source, &target);
}

#[test]
fn a_node_that_outlives_its_root_stays_on_a_client_that_has_it_and_reaches_one_that_joins() {
    let Shared {
        mut source,
        mut target,
        root,
        child,
        _asset,
    } = shared_instance();
    let bridge = bridge();
    let mut server = ServerReplication::new();
    let mut client = ClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    receive(&bridge, &mut client, &mut target);
    let id = source.world.resource::<NetworkEntityRegistry>().id_for(child).unwrap();
    let replica = target.replica(id);
    target.activate();
    let state = target.read(replica);
    target.write(
        replica,
        Player {
            local_counter: 9,
            ..state
        },
    );

    source.world.remove_parent(child);
    assert!(source.world.despawn(root));
    emit(&mut server, &mut source, &bridge);
    receive(&bridge, &mut client, &mut target);
    assert_eq!(target.world.alive_count(), 1);
    assert_eq!(target.replica(id), replica);
    assert!(target.world.get_component::<Parent>(replica).is_none());

    let state = source.read(child);
    source.write(child, Player { health: 77, ..state });
    emit(&mut server, &mut source, &bridge);
    receive(&bridge, &mut client, &mut target);
    let state = target.read(replica);
    assert_eq!((state.health, state.local_counter), (77, 9));

    assert_eq!(client.clear_peer(&mut target.world, PEER).unwrap(), 1);
    emit(&mut ServerReplication::new(), &mut source, &bridge);
    receive(&bridge, &mut ClientReplication::default(), &mut target);
    assert_eq!(target.world.alive_count(), 1);
    let state = target.read(target.replica(id));
    assert_eq!((state.health, state.local_label.as_str()), (77, "asset-private"));
}

/// A server with a node below its root that only servers have, and a client
/// with one below its child that only clients have.
struct RoleInstance {
    shared: Shared,
    secret: Entity,
    /// The places in the asset of both nodes, and of the ones below them.
    secrets: [uuid::Uuid; 2],
    effects: [uuid::Uuid; 2],
}

/// The asset of the client is the one of a build, without the nodes of the
/// server, or else the authored one with a policy that leaves them out.
fn role_instance(built: bool) -> RoleInstance {
    let [secrets, effects] = [(); 2].map(|()| [(); 2].map(|()| uuid::Uuid::new_v4()));
    let mut shared = shared_instance_with(|file| {
        let [root, child] = [0, 1].map(|index| file.nodes[index].id);
        let mut add = |[top, below]: [uuid::Uuid; 2], parent, role| {
            let mut node = NodeData::general(top, role);
            node.parent = Some(parent);
            node_assets::limit(&mut node, role);
            file.nodes.push(node);
            let mut node = NodeData::general(below, "Below");
            node.parent = Some(top);
            file.nodes.push(node);
        };
        add(effects, child, "client");
        if !built {
            add(secrets, root, "server");
        }
    });
    if !built {
        shared.target.world.insert_resource(NodeLoadPolicy::for_client([]));
    }
    let source = &mut shared.source;
    let [secret, hidden] = [7, 8].map(|health| source.spawn(health, false));
    for (node, parent, place) in [(secret, shared.root, secrets[0]), (hidden, secret, secrets[1])] {
        acacia_node::initialize_node(&mut source.world, node, NodeDimension::General).unwrap();
        source.world.set_parent(node, parent);
        let asset_id = source
            .world
            .get_component::<NodeInstanceSource>(shared.root)
            .unwrap()
            .asset_id;
        let instance = NodeInstanceSource {
            asset_id,
            source_path: String::new(),
            source_node: place,
            instance_root: shared.root,
        };
        source.world.add_component(node, instance);
    }
    source.world.add_component(secret, node_assets::role("server"));
    RoleInstance {
        shared,
        secret,
        secrets,
        effects,
    }
}

impl RoleInstance {
    /// Gives the client what the server sent, which names no node of one role.
    fn receive(&mut self, bridge: &ReplicationBridgeSession, client: &mut ClientReplication) {
        let names = |bytes: &[u8], place: &uuid::Uuid| bytes.windows(16).any(|part| part == place.as_bytes());
        while bridge.next_outbound_len().unwrap().is_some() {
            let bytes = take_bytes(bridge);
            for place in self.secrets.iter().chain(&self.effects) {
                assert!(!names(&bytes, place));
            }
            let ReplicationMessage::Snapshot(batch) = decode_replication_message(&bytes).unwrap() else {
                panic!("the server sends snapshots");
            };
            for node in batch.nodes() {
                assert!(names(&bytes, &node.source.unwrap().source_node));
            }
            let target = &mut self.shared.target;
            client
                .apply_snapshot(&mut target.world, PEER, &target.catalog, &batch)
                .unwrap();
        }
    }

    /// Asserts that the client has the root, and each of `children` with the
    /// nodes that only a client has.
    fn assert_client_has(&self, children: &[Entity]) {
        let Shared { source, target, .. } = &self.shared;
        let ids = source.world.resource::<NetworkEntityRegistry>();
        let mappings = target.world.resource::<NetworkEntityMappings>();
        let replicas = children
            .iter()
            .map(|child| target.replica(ids.id_for(*child).unwrap()))
            .collect::<Vec<_>>();
        let place = |node: Entity| {
            let source = target.world.get_component::<NodeInstanceSource>(node);
            source.unwrap().source_node
        };
        let parent = |node| target.world.get_component::<Parent>(node).unwrap().0;
        let mut parents = Vec::new();
        let mut below = 0;
        for node in target.world.entities() {
            assert!(!self.secrets.contains(&place(node)));
            if place(node) == self.effects[0] {
                assert_eq!(mappings.inbound_identity(node), None);
                parents.push(parent(node));
            } else if place(node) == self.effects[1] {
                assert_eq!(mappings.inbound_identity(node), None);
                assert_eq!(place(parent(node)), self.effects[0]);
                below += 1;
            }
        }
        parents.sort();
        let mut expected = replicas.clone();
        expected.sort();
        assert_eq!(parents, expected);
        assert_eq!(below, children.len());
        assert_eq!(target.world.entities().count(), 1 + 3 * children.len());
        for replica in replicas {
            assert_eq!(target.read(replica).health, 120);
        }
    }
}

#[test]
fn each_side_has_the_nodes_of_its_role_at_a_first_and_a_late_join() {
    for built in [true, false] {
        let mut instance = role_instance(built);
        let child = instance.shared.child;
        let bridge = bridge();
        let mut client = ClientReplication::default();
        emit(&mut ServerReplication::new(), &mut instance.shared.source, &bridge);
        instance.receive(&bridge, &mut client);
        instance.assert_client_has(&[child]);
        instance.shared.target.activate();
        instance.assert_client_has(&[child]);

        let target = &mut instance.shared.target.world;
        assert_eq!(client.clear_peer(target, PEER).unwrap(), 2);
        assert_eq!(target.alive_count(), 0);
        let copy = {
            let root = instance.shared.root;
            instance.shared.source.world.clone_entity_recursive(child, Some(root))
        };
        emit(&mut ServerReplication::new(), &mut instance.shared.source, &bridge);
        instance.receive(&bridge, &mut ClientReplication::default());
        instance.assert_client_has(&[child, copy.unwrap()]);
    }
}

#[test]
fn a_node_that_comes_back_into_view_brings_the_nodes_of_the_client() {
    for built in [true, false] {
        let mut instance = role_instance(built);
        let RoleInstance { secret, .. } = instance;
        let child = instance.shared.child;
        let bridge = bridge();
        let mut server = ServerReplication::new();
        let mut client = ClientReplication::default();
        let world = &mut instance.shared.source.world;
        world.insert_resource(bridge.clone());
        world.insert_resource(InterestTracker::new(InterestConfig::new(50.0)));
        world.track(child, Vector3::ZERO, NetworkVisibility::Spatial).unwrap();
        let far = Vec3::splat(500.0);
        world
            .track(secret, far.to_script(), NetworkVisibility::Spatial)
            .unwrap();
        for (origin, sees) in [(Vec3::ZERO, true), (far, false), (Vec3::ZERO, true)] {
            let world = &mut instance.shared.source.world;
            world.set_view(PEER, origin.to_script(), 50.0).unwrap();
            net_interest_update(world);
            emit(&mut server, &mut instance.shared.source, &bridge);
            instance.receive(&bridge, &mut client);
            if sees {
                instance.assert_client_has(&[child]);
            } else {
                assert_eq!(instance.shared.target.world.alive_count(), 0);
            }
        }
    }
}

#[test]
fn a_node_of_only_the_server_that_moves_out_reaches_a_client_that_can_make_it() {
    let mut instance = role_instance(true);
    let Shared { root, child, .. } = instance.shared;
    let bridge = bridge();
    let mut server = ServerReplication::new();
    let mut client = ClientReplication::default();
    let source = &mut instance.shared.source;
    source.world.set_parent(child, instance.secret);
    emit(&mut server, source, &bridge);
    assert_eq!(bridge.next_outbound_len().unwrap(), None);

    source.world.set_parent(child, root);
    emit(&mut server, source, &bridge);
    instance.receive(&bridge, &mut client);
    instance.assert_client_has(&[child]);

    let source = &mut instance.shared.source;
    source.world.set_parent(child, instance.secret);
    emit(&mut server, source, &bridge);
    instance.receive(&bridge, &mut client);
    assert_eq!(instance.shared.target.world.alive_count(), 0);
}
