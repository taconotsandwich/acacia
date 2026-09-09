use super::*;
use acacia_net::authority::NetworkOwner;
use acacia_net::replication::{
    NetworkEntityRegistryDomain, NetworkIdentityError, NetworkScriptCommands, NetworkScriptExt,
};
use acacia_script_rs::access::{EventAccessRegistry, ResourceAccessRegistry};
use acacia_script_rs::ctx::ScriptSeams;
use acacia_scripting_core::script_commands::{flush_core_commands, DeferredWorldScope};

fn setup() -> (World, Entity, ScriptSeams) {
    let mut world = World::new();
    let entity = world.spawn();
    let mut registry = NetworkEntityRegistry::new();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
        .unwrap();
    world.insert_resource(registry);
    world.insert_resource(bridge());
    world.insert_resource(NetworkScriptCommands::default());
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<NetworkScriptCommands>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    (world, entity, seams)
}

fn queue_owner(world: &World, entity: Entity, seams: &ScriptSeams, owner: Option<ConnectionId>) {
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(world),
        seams,
    );
    ctx.set_network_owner(entity, owner).unwrap();
}

#[test]
fn rust_ownership_changes_share_structural_order_and_scope_rollback() {
    let (mut world, entity, seams) = setup();
    let mut scope = DeferredWorldScope::enter(&mut world);
    queue_owner(scope.world(), entity, &seams, Some(PEER));
    assert!(scope
        .world()
        .get_component::<NetworkOwner>(entity)
        .is_none());
    {
        let mut discarded = DeferredWorldScope::enter(scope.world());
        queue_owner(discarded.world(), entity, &seams, None);
    }
    scope.commit();
    flush_core_commands(&mut world);
    assert_eq!(world.get_component::<NetworkOwner>(entity).unwrap().0, PEER);

    let mut scope = DeferredWorldScope::enter(&mut world);
    queue_owner(scope.world(), entity, &seams, None);
    queue_owner(scope.world(), entity, &seams, Some(PEER));
    queue_owner(scope.world(), entity, &seams, None);
    scope.commit();
    flush_core_commands(&mut world);
    assert!(world.get_component::<NetworkOwner>(entity).is_none());
}

#[test]
fn queued_ownership_revalidates_entity_peer_and_session_at_flush() {
    for invalidation in 0..3 {
        let (mut world, entity, seams) = setup();
        let mut scope = DeferredWorldScope::enter(&mut world);
        queue_owner(scope.world(), entity, &seams, Some(PEER));
        scope.commit();
        match invalidation {
            0 => {
                world.despawn(entity);
            }
            1 => {
                assert!(world
                    .resource::<ReplicationBridgeSession>()
                    .disconnect_peer(PEER));
            }
            _ => {
                let bridge = world.resource::<ReplicationBridgeSession>();
                bridge.transition(ReplicationBridgeRole::Server, 2).unwrap();
                bridge.connect_peer(PEER).unwrap();
            }
        }
        flush_core_commands(&mut world);
        assert!(world.get_component::<NetworkOwner>(entity).is_none());
    }
}

#[test]
fn rust_ownership_requires_authority_and_a_host_command_scope() {
    let (world, entity, seams) = setup();
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    assert_eq!(
        ctx.set_network_owner(entity, Some(PEER)),
        Err(NetworkIdentityError::CommandsUnavailable)
    );
    assert_eq!(
        ctx.set_network_owner(entity, Some(ConnectionId(99))),
        Err(NetworkIdentityError::OwnerNotConnected)
    );
    world
        .resource::<ReplicationBridgeSession>()
        .transition(ReplicationBridgeRole::Client, 2)
        .unwrap();
    assert_eq!(
        ctx.set_network_owner(entity, Some(PEER)),
        Err(NetworkIdentityError::NotAuthority)
    );
}
