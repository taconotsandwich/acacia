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
                .resource_mut::<acacia_scripting_core::ScriptReferenceFieldRegistry>()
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
    use acacia_script_rs::access::{EventAccessRegistry, ResourceAccessRegistry};
    use acacia_script_rs::ctx::ScriptSeams;
    use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
    let mut source = Fixture::new(false);
    source
        .world
        .insert_resource(source.registry.script_reference_fields().unwrap());
    source.world.insert_resource(bridge());
    source
        .world
        .insert_resource(NetworkScriptCommands::default());
    let mut file = node_assets::file();
    file.nodes[0].scripts.insert(
        source.registry.iter().next().unwrap().name().to_string(),
        Value::Table(
            [("health".into(), Value::Integer(90))]
                .into_iter()
                .collect(),
        ),
    );
    let (asset_id, _handle) = node_assets::install(&mut source.world, file, false);
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<NetworkScriptCommands>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
        .with_assets(acacia_script_rs::AssetSeam::local());
    let caller = source.world.spawn();
    let mut scope = DeferredWorldScope::enter(&mut source.world);
    let root = {
        let mut ctx = ScriptCtx::new(
            caller,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(scope.world()),
            &seams,
        );
        let asset = ctx
            .load_asset_by_id::<acacia_script_rs::NodeAsset>(asset_id)
            .unwrap();
        let root = ctx
            .spawn_node(&asset, acacia_script_rs::SpawnOptions::default())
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
    assert_eq!(
        source.world.get_component::<NetworkOwner>(root).unwrap().0,
        PEER
    );
    source.activate();
    let bridge = bridge();
    emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
    let batch = take_batch(&bridge);
    let root_id = source
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(root)
        .unwrap();
    assert_eq!(batch.spawns().len(), 2);
    assert!(
        batch
            .owners()
            .iter()
            .any(|owner| owner.entity() == root_id && owner.owner() == Some(PEER))
    );
}
