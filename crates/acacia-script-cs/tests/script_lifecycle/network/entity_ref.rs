//! An `EntityRef` RPC argument travels as the network id of a replicated
//! entity, and the receiver resolves that id to its own entity: the server
//! through its registry, a client through its inbound mappings. A Rust
//! handler receives the resolved entity, as a C# handler does.
use super::*;
use acacia_net::replication::{NetworkEntityId, network_entity};
use acacia_net::rpc::RpcTarget;
use acacia_net::rpc::generated::method_id;
use std::sync::Mutex;

const TARGET: u64 = method_id("Acacia.Test.Actor::Target");
const SHOW_TARGET: u64 = method_id("Acacia.Test.Actor::ShowTarget");

static RECEIVED: Mutex<Option<EntityRef>> = Mutex::new(None);

/// What the Rust mirror's `Target` and `ShowTarget` handlers do with the
/// reference.
pub(super) fn receive(target: EntityRef) {
    *RECEIVED.lock().unwrap() = Some(target);
}

/// The arguments of a call whose only parameter is an `EntityRef` naming the
/// entity with network id `id`.
fn arguments(id: NetworkEntityId) -> Vec<u8> {
    let mut bytes = Vec::new();
    acacia_net::core::codec::encode_bounded_into_str(&(Some(id),), &mut bytes).unwrap();
    bytes
}

/// A Rust client names the replicated entity it owns; the C# server receives
/// its own entity. The C# server names it back; the Rust client's handler
/// receives its replica. A C# script cannot send a live entity that has no
/// network identity.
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
        assert_eq!((probe.send_show_target)(handle, entity_bits(entity)), 0);
    })
    .expect("no world is bound");
    server.world.despawn(plain);
    pump(server, client, registry);
    assert_eq!(network_entity(&client.world, id), Some(replica));
    assert_eq!(
        RECEIVED.lock().unwrap().take(),
        Some(EntityRef(Some(replica)))
    );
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
