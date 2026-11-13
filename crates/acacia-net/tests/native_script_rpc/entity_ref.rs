//! An `EntityRef` argument names a local entity, as a C# `EntityRef` does:
//! the sender sends the network id its mappings give the entity, and the
//! handler receives the entity the receiver's mappings give that id.
use super::*;
use acacia_net::core::codec::encode_bounded_into_str;
use acacia_net::replication::{NetworkEntityId, NetworkEntityRegistry};
use acacia_net::rpc::generated::decode_arguments;
use acacia_net::rpc::{RpcTarget, ScriptRpcError, queue_script_rpc};
use acacia_script_rs::rpc::ScriptRpcInvocationError;

#[test]
fn a_handler_receives_the_local_entity_an_entity_ref_names() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| {
        Player::send_aim(ctx, EntityRef(Some(replica))).unwrap();
    });
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).aimed, Some(EntityRef(Some(entity))));

    let dead = server.app.world.spawn();
    server.app.world.despawn(dead);
    server.send(entity, true, |ctx| {
        let targets = vec![
            EntityRef(Some(entity)),
            EntityRef(Some(dead)),
            EntityRef(None),
        ];
        Player::send_mark(ctx, targets).unwrap();
    });
    pump(&mut server, &mut client);
    // A dead entity goes out as none, as C# sends it.
    assert_eq!(
        client.read(replica).marked,
        [EntityRef(Some(replica)), EntityRef(None), EntityRef(None)]
    );
}

#[test]
fn a_live_entity_without_a_network_identity_cannot_be_named() {
    let (mut server, _client, entity, _replica) = ready_pair();
    let plain = server.app.world.spawn();
    server.send(entity, false, |ctx| {
        assert_eq!(
            Player::send_mark(ctx, vec![EntityRef(Some(plain))]),
            Err(ScriptRpcError::EntityNotNetworked)
        );
    });
}

#[test]
fn an_id_the_receiver_does_not_map_arrives_as_none() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let mut arguments = Vec::new();
    encode_bounded_into_str(&(vec![NetworkEntityId::new(999)],), &mut arguments).unwrap();
    queue_script_rpc(
        &mut server.app.world,
        entity,
        method_id("Game.Player::Mark"),
        Some(RpcTarget::All),
        &arguments,
    )
    .unwrap();
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).marked, [EntityRef(None)]);
}

#[test]
fn a_receiver_that_cannot_reach_its_mappings_rejects_an_entity_ref() {
    let mut server = Fixture::new(ReplicationBridgeRole::Server);
    let entity = server.spawn();
    server.app.world.remove_resource::<NetworkEntityRegistry>();
    server.app.world.remove_resource::<NetworkEntityMappings>();
    let mut named = Vec::new();
    encode_bounded_into_str(&(NetworkEntityId::new(1),), &mut named).unwrap();
    server.send(entity, false, |ctx| {
        assert_eq!(
            decode_arguments::<(EntityRef,)>(ctx, &named),
            Err(ScriptRpcInvocationError::InvalidArguments)
        );
        // A reference to no entity needs no mappings.
        assert_eq!(
            decode_arguments::<(EntityRef,)>(ctx, &[0]),
            Ok((EntityRef(None),))
        );
    });
}
