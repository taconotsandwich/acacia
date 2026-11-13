//! An `EntityRef` RPC argument travels as the network id of a replicated
//! entity, and the receiver resolves that id to its own entity: the server
//! through its registry, a client through its inbound mappings.
use super::*;
use acacia_net::replication::NetworkEntityId;
use acacia_net::rpc::generated::method_id;
use acacia_net::rpc::{RpcTarget, ScriptRpcDirection, ScriptRpcInbox, ScriptRpcMethod};

const TARGET: u64 = method_id("Acacia.Test.Actor::Target");
const SHOW_TARGET: u64 = method_id("Acacia.Test.Actor::ShowTarget");

/// Registers the C# actor's `EntityRef` RPCs, which the Rust mirror does not
/// declare, so both peers offer the same schema and the Rust peer can send
/// them.
pub(super) fn register_methods(world: &mut World) {
    let script_type = ActorMirror::RPC_METHODS[0].script_type;
    let signature = method_id("acacia.rpc:entityref");
    let mut inbox = world.resource_mut::<ScriptRpcInbox>();
    for (id, direction, require_owner) in [
        (TARGET, ScriptRpcDirection::Server, true),
        (SHOW_TARGET, ScriptRpcDirection::Client, false),
    ] {
        inbox
            .register(ScriptRpcMethod {
                id,
                script_type,
                signature,
                direction,
                require_owner,
                predict: false,
            })
            .unwrap();
    }
}

/// The arguments of a call whose only parameter is an `EntityRef` naming `id`.
fn arguments(id: NetworkEntityId) -> Vec<u8> {
    let mut bytes = Vec::new();
    acacia_net::core::codec::encode_bounded_into_str(&(Some(id.get()),), &mut bytes).unwrap();
    bytes
}

/// A Rust client names the replicated entity it owns; the C# server receives
/// its own entity. A C# script cannot send a live entity that has no network
/// identity.
pub(super) fn managed_server(
    server: &mut App,
    client: &mut App,
    registry: &NativeScriptRegistry,
    probe: &Probe,
    entities: (Entity, Entity),
    handle: u64,
) {
    let (entity, replica) = entities;
    let id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    acacia_net::rpc::queue_script_rpc(&mut client.world, replica, TARGET, None, &arguments(id))
        .unwrap();
    pump(server, client, registry);
    let plain = server.world.spawn();
    enter_world(&mut server.world, |_| {
        assert_eq!((probe.verify_target)(handle, entity_bits(entity)), 0);
        assert_eq!((probe.send_show_target)(handle, entity_bits(plain)), 2);
    })
    .expect("no world is bound");
    server.world.despawn(plain);
}

/// A Rust server names the replicated entity; the C# client receives the
/// replica it maps that id to.
pub(super) fn managed_client(
    server: &mut App,
    client: &mut App,
    probe: &Probe,
    entities: (Entity, Entity),
    handle: u64,
) {
    let (entity, replica) = entities;
    let id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    acacia_net::rpc::queue_script_rpc(
        &mut server.world,
        entity,
        SHOW_TARGET,
        Some(RpcTarget::All),
        &arguments(id),
    )
    .unwrap();
    for _ in 0..24 {
        server.update();
        client.update();
    }
    enter_world(&mut client.world, |_| {
        assert_eq!((probe.verify_target)(handle, entity_bits(replica)), 0);
    })
    .expect("no world is bound");
}
