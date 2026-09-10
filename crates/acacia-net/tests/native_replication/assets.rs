use super::*;
use acacia_binary::Value;
use acacia_ecs::hierarchy::Parent;
use acacia_node::{NodeDimension, NodeInstanceSource};

#[path = "../../src/tests/node_assets.rs"]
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
