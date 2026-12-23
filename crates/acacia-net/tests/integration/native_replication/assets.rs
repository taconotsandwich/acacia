use super::*;
use acacia_binary::Value;
use acacia_ecs::hierarchy::Parent;
use acacia_node::{NodeDimension, NodeInstanceSource};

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
        let mut server = EcsIrServerReplication::new();
        emit(&mut server, &mut source, &bridge);
        let batch = take_batch(&bridge);
        assert_eq!(batch.spawns().len(), 2);
        let registry = source.world.resource::<NetworkEntityRegistry>();
        let root_id = registry.id_for(root).unwrap();
        let child_id = registry.id_for(child).unwrap();
        drop(registry);
        let mut client = EcsIrClientReplication::default();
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
        let asset = ctx
            .load_asset_by_id::<acacia_script_host::ctx::NodeAsset>(asset_id)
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
    emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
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

fn receive(bridge: &ReplicationBridgeSession, client: &mut EcsIrClientReplication, target: &mut Fixture) {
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
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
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
    emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
    receive(&bridge, &mut EcsIrClientReplication::default(), &mut target);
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
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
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
    emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
    receive(&bridge, &mut EcsIrClientReplication::default(), &mut target);
    assert_eq!(target.world.alive_count(), 1);
    let state = target.read(target.replica(id));
    assert_eq!((state.health, state.local_label.as_str()), (77, "asset-private"));
}
