use super::*;
use acacia_net::replication::{network_input_ack, set_network_owner};
use acacia_net::rpc::{ScriptRpcError, ScriptRpcPhase};

#[test]
fn authoritative_correction_replays_only_unacknowledged_inputs_across_sequence_wrap() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| {
        Player::send_step(ctx, 10, u32::MAX).unwrap()
    });
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    assert_eq!(client.read(replica).authority_updates, 0);
    assert_eq!(server.read(entity).number, 0);
    assert!(client.app.world.is_alive(replica));
    transfer(&client, &server);
    server.app.update();
    assert_eq!(server.read(entity).number, 3);
    client.send(replica, true, |ctx| Player::send_step(ctx, 10, 0).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 20);
    transfer(&server, &client);
    client.app.update();
    let predicted = client.read(replica);
    assert_eq!(predicted.number, 13);
    assert_eq!(predicted.authority_updates, 1);
    assert_eq!(
        predicted.phases,
        [
            ScriptRpcPhase::Prediction,
            ScriptRpcPhase::Prediction,
            ScriptRpcPhase::Replay
        ]
    );
    assert_eq!(
        network_input_ack(
            &client.app.world,
            replica,
            ScriptTypeId::from_name(SCRIPT).0
        )
        .unwrap()
        .sequence
        .0,
        u32::MAX
    );
    transfer(&client, &server);
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 6);
    assert_eq!(client.read(replica).number, 6);
    assert_eq!(client.read(replica).authority_updates, 2);
    assert_eq!(client.read(replica).phases.len(), 3);
    assert!(client.app.world.is_alive(replica));
}

#[test]
fn losing_ownership_restores_authoritative_fields_and_rejects_new_prediction() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10, 9).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    set_network_owner(&mut server.app.world, entity, None).unwrap();
    server.app.update();
    transfer(&server, &client);
    client.app.update();
    assert_eq!(client.read(replica).number, 0);
    client.send(replica, true, |ctx| {
        assert_eq!(
            Player::send_step(ctx, 10, 10),
            Err(ScriptRpcError::NotOwner)
        );
    });
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 0);
}

#[test]
fn native_transport_predicts_before_the_server_runs_and_settles_to_authority() {
    let (mut server, mut client, peer, upstream) = transport::pair();
    let entity = server.spawn();
    set_network_owner(&mut server.app.world, entity, Some(peer)).unwrap();
    transport::tick(&mut server, &mut client);
    let id = server
        .app
        .world
        .resource::<acacia_net::replication::NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(upstream, id)
        .unwrap()
        .unwrap();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10, 1).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    assert_eq!(server.read(entity).number, 0);
    transport::tick(&mut server, &mut client);
    assert_eq!(client.read(replica).number, 3);
    assert_eq!(server.read(entity).number, 3);
    transport::stop(&client);
    transport::stop(&server);
}

#[test]
fn incomplete_authoritative_prediction_state_disconnects_without_replaying_it() {
    use acacia_net::replication::script::{
        decode_script_snapshot, encode_script_snapshot, ScriptSnapshot,
    };
    use acacia_net::replication::{
        decode_ecs_ir_message, encode_ecs_ir_message, EcsIrMessage, EcsIrSnapshotBatch,
    };
    let (mut server, mut client, _, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10, 1).unwrap());
    client.app.update();
    transfer(&client, &server);
    server.app.update();
    let bridge = server
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .clone();
    let mut found = false;
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
        let EcsIrMessage::Snapshot(batch) = decode_ecs_ir_message(&bytes).unwrap() else {
            continue;
        };
        let full = decode_script_snapshot(&batch.scripts()[0]).unwrap();
        assert_eq!(full.fields().len(), 2);
        let partial = ScriptSnapshot::try_new(
            full.entity(),
            full.script_type_id(),
            full.layout_id(),
            full.network_schema_id(),
            full.fields()[..1].to_vec(),
            None,
        )
        .unwrap();
        let partial = EcsIrSnapshotBatch::new(
            batch.sequence(),
            batch.time(),
            vec![],
            vec![],
            vec![],
            vec![encode_script_snapshot(&partial).unwrap()],
        )
        .unwrap();
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .push_inbound(
                PEER,
                &encode_ecs_ir_message(&EcsIrMessage::Snapshot(partial)).unwrap(),
            )
            .unwrap();
        found = true;
    }
    assert!(found);
    client.app.update();
    assert!(client
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .peers()
        .is_empty());
    assert!(!client.app.world.is_alive(replica));
}
