use acacia_ecs::World;

use crate::replication::{network_identity, EcsIrReplicationStatus, ReplicationBridgeSession};

use super::{ScriptRpcInbox, ScriptRpcInvocation};

/// Take the next invocation whose session, entity, and authority remain valid.
/// Call immediately before entering the target script's callback scope.
pub fn take_script_rpc(world: &mut World) -> Option<ScriptRpcInvocation> {
    let bridge = world.get_resource::<ReplicationBridgeSession>()?.clone();
    let peers = bridge.peers();
    world
        .get_resource_mut::<ScriptRpcInbox>()?
        .synchronize(bridge.status().generation, &peers);
    loop {
        let invocation = world.get_resource_mut::<ScriptRpcInbox>()?.pop()?;
        if !world
            .get_resource::<EcsIrReplicationStatus>()
            .is_some_and(|status| status.current_peer_ready(&bridge, invocation.context.sender))
        {
            continue;
        }
        let Some(identity) = network_identity(world, invocation.context.entity) else {
            continue;
        };
        if identity.network_id != invocation.context.network_entity
            || (invocation.method.require_owner
                && identity.owner != Some(invocation.context.sender))
            || world
                .get_resource::<ScriptRpcInbox>()?
                .method(invocation.method.id)
                != Some(invocation.method)
        {
            continue;
        }
        if invocation.attachment_identity.is_some_and(|identity| {
            super::dispatch::attachment_identity(
                world,
                invocation.context.entity,
                invocation.method.script_type,
            ) != Some(identity)
        }) {
            continue;
        }
        return Some(invocation);
    }
}
