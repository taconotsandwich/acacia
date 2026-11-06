use super::*;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_net::replication::entity::{InboundEntityDomain, InboundEntityLeaseState};
use acacia_node::{NodeDimension, NodeMarker, initialize_node};

#[test]
fn replicated_nodes_hydrate_new_reserved_and_shared_entities_before_scripts() {
    for mixed in [false, true] {
        for lease in [
            None,
            Some(InboundEntityDomain::EcsIr),
            Some(InboundEntityDomain::Components),
        ] {
            let mut source = Fixture::new(mixed);
            let mut target = Fixture::new(mixed);
            let entity = source.spawn(120, mixed);
            initialize_node(&mut source.world, entity, NodeDimension::D2).unwrap();
            source
                .world
                .get_component_mut::<LocalTransform2D>(entity)
                .unwrap()
                .position = glam::Vec2::new(12.0, -8.0);
            source.world.propagate_transforms_2d();
            let bridge = bridge();
            emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
            let batch = take_batch(&bridge);
            let id = batch.spawns()[0];
            assert_eq!(batch.nodes()[0].dimension, NodeDimension::D2);
            let reserved = lease.map(|domain| {
                let entity = target.world.spawn();
                acacia_node::register_node_runtime_components(&mut target.world);
                target.world.add_component(
                    entity,
                    LocalTransform2D {
                        position: glam::Vec2::new(3.0, 7.0),
                        ..LocalTransform2D::identity()
                    },
                );
                let mappings = target.world.resource_mut::<NetworkEntityMappings>();
                if domain == InboundEntityDomain::EcsIr {
                    mappings.reserve(PEER, id, entity, domain).unwrap();
                } else {
                    mappings.insert(PEER, id, entity, domain).unwrap();
                }
                entity
            });
            let mut client = EcsIrClientReplication::default();
            client
                .apply_snapshot(&mut target.world, PEER, &target.catalog, &batch)
                .unwrap();
            let replica = target.replica(id);
            if let Some(reserved) = reserved {
                assert_eq!(replica, reserved);
                assert_eq!(
                    target
                        .world
                        .get_component::<LocalTransform2D>(replica)
                        .unwrap()
                        .position,
                    glam::Vec2::new(12.0, -8.0)
                );
            }
            assert_eq!(target.world.alive_count(), 1);
            assert!(target.world.get_component::<NodeMarker>(replica).is_some());
            assert!(
                target
                    .world
                    .get_component::<GlobalTransform2D>(replica)
                    .is_some()
            );
            assert_eq!(
                acacia_node::node_dimension(&target.world, replica),
                Some(NodeDimension::D2)
            );
            target.activate();
            assert_eq!(target.read(replica).awake_health, 120);
            assert_eq!(
                target
                    .world
                    .resource::<NetworkEntityMappings>()
                    .inbound_state(PEER, id, InboundEntityDomain::EcsIr)
                    .unwrap(),
                Some(InboundEntityLeaseState::Active)
            );
        }
    }
}

#[test]
fn conflicting_node_dimension_rejects_the_whole_snapshot_without_mutation() {
    let mut source = Fixture::new(false);
    let mut target = Fixture::new(false);
    let entity = source.spawn(120, false);
    initialize_node(&mut source.world, entity, NodeDimension::D2).unwrap();
    let bridge = bridge();
    emit(&mut EcsIrServerReplication::new(), &mut source, &bridge);
    let batch = take_batch(&bridge);
    let id = batch.spawns()[0];
    let existing = acacia_node::create_node(&mut target.world, NodeDimension::General);
    target
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(PEER, id, existing, InboundEntityDomain::EcsIr)
        .unwrap();
    let mut client = EcsIrClientReplication::default();
    assert!(matches!(
        client.apply_snapshot(&mut target.world, PEER, &target.catalog, &batch),
        Err(acacia_net::replication::EcsIrClientApplyError::NodeInitialization(_))
    ));
    assert_eq!(target.world.alive_count(), 1);
    assert_eq!(
        acacia_node::node_dimension(&target.world, existing),
        Some(NodeDimension::General)
    );
    assert!(
        target
            .world
            .get_component::<LocalTransform2D>(existing)
            .is_none()
    );
    assert!(
        target
            .world
            .get_component::<PendingScriptFields>(existing)
            .is_none()
    );
    assert_eq!(
        target
            .world
            .resource::<NetworkEntityMappings>()
            .inbound_state(PEER, id, InboundEntityDomain::EcsIr)
            .unwrap(),
        Some(InboundEntityLeaseState::Reserved)
    );
}
