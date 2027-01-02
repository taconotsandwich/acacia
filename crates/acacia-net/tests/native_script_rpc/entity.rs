//! An `Entity` argument names a local entity, as a C# `Entity` does:
//! the sender sends the network id its mappings give the entity, and the
//! handler receives the entity the receiver's mappings give that id.
use super::*;
use acacia_core::engine::EntityBits;
use acacia_net::NetError;
use acacia_net::core::codec::encode_bounded_value_into;
use acacia_net::core::wire::NetWire;
use acacia_net::replication::{NetworkEntityId, NetworkEntityRegistry};
use acacia_net::rpc::generated::decode_arguments;
use acacia_net::rpc::{RpcTarget, queue_script_rpc};
use acacia_script_host::rpc::ScriptRpcInvocationError;

#[test]
fn a_handler_receives_the_local_entity_for_the_network_id() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| {
        Player::send_aim(ctx, replica).unwrap();
    });
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).aimed, Some(entity));

    let dead = server.app.world.spawn();
    server.app.world.despawn(dead);
    server.send(entity, true, |ctx| {
        let targets = vec![entity, dead, Entity::PLACEHOLDER];
        Player::send_mark(ctx, targets).unwrap();
    });
    pump(&mut server, &mut client);
    // A dead entity goes out as none, as C# sends it.
    assert_eq!(
        client.read(replica).marked,
        [replica, Entity::PLACEHOLDER, Entity::PLACEHOLDER]
    );
}

#[test]
fn a_live_entity_without_a_network_identity_cannot_be_named() {
    let (mut server, _client, entity, _replica) = ready_pair();
    let plain = server.app.world.spawn();
    server.send(entity, false, |ctx| {
        assert!(matches!(
            Player::send_mark(ctx, vec![plain]),
            Err(NetError::Transport(_))
        ));
    });
}

#[test]
fn an_id_the_receiver_does_not_map_arrives_as_none() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let mut arguments = Vec::new();
    encode_bounded_value_into(&(vec![NetworkEntityId::new(999)],), &mut arguments).unwrap();
    queue_script_rpc(
        &mut server.app.world,
        entity,
        method_id("Game.Player::Mark"),
        Some(RpcTarget::All),
        &arguments,
    )
    .unwrap();
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).marked, [Entity::PLACEHOLDER]);
}

#[test]
fn a_receiver_without_mappings_rejects_a_present_entity() {
    let mut server = Fixture::new(SessionRole::Server);
    let entity = server.spawn();
    server.app.world.remove_resource::<NetworkEntityRegistry>();
    server.app.world.remove_resource::<NetworkEntityMappings>();
    let mut named = Vec::new();
    encode_bounded_value_into(&(NetworkEntityId::new(1),), &mut named).unwrap();
    server.send(entity, false, |ctx| {
        assert_eq!(
            decode_arguments(ctx, &named, Entity::decode),
            Err(ScriptRpcInvocationError::InvalidArguments)
        );
        // A reference to no entity needs no mappings.
        assert_eq!(decode_arguments(ctx, &[0], Entity::decode), Ok(Entity::PLACEHOLDER));
    });
}

#[test]
fn either_replication_table_can_resolve_a_live_entity() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let id = server
        .app
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let mut bytes = Vec::new();
    encode_bounded_value_into(&Some(id), &mut bytes).unwrap();

    server.app.world.remove_resource::<NetworkEntityMappings>();
    server.send(entity, false, |ctx| {
        assert_eq!(decode_arguments(ctx, &bytes, Entity::decode), Ok(entity));
    });

    client.app.world.remove_resource::<NetworkEntityRegistry>();
    client.send(replica, false, |ctx| {
        assert_eq!(decode_arguments(ctx, &bytes, Entity::decode), Ok(replica));
    });
}
