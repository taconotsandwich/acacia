use super::*;
use acacia_net::NetError;
use acacia_net::replication::{network_input_ack, set_network_owner};
use acacia_net::rpc::RpcPhase;

#[test]
fn authoritative_correction_replays_only_unacknowledged_inputs_across_sequence_wrap() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(u64::from(u32::MAX));
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    assert_eq!(client.read(replica).authority_updates, 0);
    assert_eq!(server.read(entity).number, 0);
    assert!(client.app.world.is_alive(replica));
    transfer(&client, &server);
    server.app.update();
    assert_eq!(server.read(entity).number, 3);
    client.at_fixed_step(1 << 32);
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 20);
    transfer(&server, &client);
    client.app.update();
    let predicted = client.read(replica);
    assert_eq!(predicted.number, 13);
    assert_eq!(predicted.authority_updates, 1);
    assert_eq!(
        predicted.phases,
        [RpcPhase::Prediction, RpcPhase::Prediction, RpcPhase::Replay]
    );
    assert_eq!(
        network_input_ack(&client.app.world, replica, ScriptTypeId::from_name(SCRIPT).value())
            .unwrap()
            .sequence,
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
fn a_wrong_prediction_of_a_field_the_server_left_alone_is_corrected() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let mut state = server.read(entity);
    state.number = 3;
    server.write(entity, state.clone());
    pump(&mut server, &mut client);
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 13);
    state.number = 0;
    server.write(entity, state);
    transfer(&client, &server);
    server.app.update();
    assert_eq!(server.read(entity).number, 3);
    transfer(&server, &client);
    client.app.update();
    assert_eq!(client.read(replica).number, 3);
}

#[test]
fn a_change_to_another_field_replays_an_input_once_over_the_received_value() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    let mut state = server.read(entity);
    state.authority_updates = 5;
    server.write(entity, state);
    server.app.update();
    transfer(&server, &client);
    client.app.update();
    let predicted = client.read(replica);
    assert_eq!((predicted.number, predicted.authority_updates), (10, 5));
    assert_eq!(predicted.phases, [RpcPhase::Prediction, RpcPhase::Replay]);
    transfer(&client, &server);
    pump(&mut server, &mut client);
    let settled = client.read(replica);
    assert_eq!((settled.number, settled.authority_updates), (3, 6));
}

#[test]
fn losing_ownership_restores_authoritative_fields_and_rejects_new_prediction() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    assert_eq!(client.read(replica).number, 10);
    set_network_owner(&mut server.app.world, entity, None).unwrap();
    server.app.update();
    transfer(&server, &client);
    client.app.update();
    assert_eq!(client.read(replica).number, 0);
    client.send(replica, true, |ctx| {
        assert_eq!(Player::send_step(ctx, 10), Err(NetError::Conflict));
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
        .resolve(upstream, id)
        .unwrap();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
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
        ScriptSnapshot, decode_script_snapshot, discover_world_script_replication_catalog, encode_script_snapshot,
    };
    use acacia_net::replication::{
        ReplicationMessage, SnapshotBatch, decode_replication_message, encode_replication_message,
    };
    let (mut server, mut client, _, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_step(ctx, 10).unwrap());
    client.app.update();
    transfer(&client, &server);
    server.app.update();
    let bridge = server.app.world.resource::<ReplicationBridgeSession>().clone();
    let catalog = discover_world_script_replication_catalog(&server.app.world).unwrap();
    let mut found = false;
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
        let ReplicationMessage::Snapshot(batch) = decode_replication_message(&bytes).unwrap() else {
            continue;
        };
        let full = decode_script_snapshot(&catalog, &batch.scripts()[0]).unwrap();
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
        let partial = SnapshotBatch::new(
            batch.sequence(),
            batch.time(),
            vec![],
            vec![],
            vec![],
            vec![encode_script_snapshot(&catalog, &partial).unwrap()],
        )
        .unwrap()
        .with_input_acks(batch.input_acks().to_vec())
        .unwrap();
        assert_eq!(partial.input_acks().len(), 1);
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .push_inbound(
                PEER,
                &encode_replication_message(&ReplicationMessage::Snapshot(partial)).unwrap(),
            )
            .unwrap();
        found = true;
    }
    assert!(found);
    client.app.update();
    assert!(
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .peers()
            .is_empty()
    );
    assert!(!client.app.world.is_alive(replica));
}

#[test]
fn predicted_sends_in_consecutive_steps_both_apply() {
    let (mut server, mut client, entity, replica) = ready_pair();
    for (step, value) in [(301, 11), (302, 12)] {
        client.at_fixed_step(step);
        client.send(replica, true, |ctx| Player::send_predicted_input(ctx, value).unwrap());
    }
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).calls, 2);
    assert_eq!(server.read(entity).number, 12);
    let script = ScriptTypeId::from_name(SCRIPT).value();
    let ack = network_input_ack(&client.app.world, replica, script).unwrap();
    assert_eq!(ack.sequence, 302);
}

#[test]
fn second_send_in_one_step_is_rejected_as_a_replay() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(301);
    for value in [11, 12] {
        client.send(replica, true, |ctx| Player::send_predicted_input(ctx, value).unwrap());
    }
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).calls, 1);
    assert_eq!(server.read(entity).number, 11);
    assert_eq!(client.read(replica).number, 11);
}

#[test]
fn script_rpc_uses_each_scheduled_fixed_step() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let mut fixed = acacia_ecs::FixedTimestep::new();
    fixed.tick_count = 300;
    fixed.delta_secs = fixed.fixed_delta_secs * 2.0;
    client.app.world.insert_resource(fixed);
    client.app.add_exclusive_system_to_set(
        acacia_ecs::Phase::FixedUpdate,
        "test_input_send",
        move |world: &mut World| {
            let step = world.resource::<acacia_ecs::FixedTimestep>().tick_count;
            let payload = postcard::to_allocvec(&(step,)).unwrap();
            acacia_net::rpc::queue_script_rpc(world, replica, method_id("Game.Player::PredictedInput"), None, &payload)
                .unwrap();
        },
    );

    client.app.update();
    client.app.world.resource_mut::<acacia_ecs::FixedTimestep>().delta_secs = 0.0;
    pump(&mut server, &mut client);

    assert_eq!(server.read(entity).calls, 2);
    assert_eq!(server.read(entity).number, 302);
    let script = ScriptTypeId::from_name(SCRIPT).value();
    let ack = network_input_ack(&client.app.world, replica, script).unwrap();
    assert_eq!(ack.sequence, 302);
}

#[test]
fn generated_send_uses_the_last_scheduler_step_when_the_script_clock_lags() {
    let (mut server, mut client, entity, replica) = ready_pair();
    let mut fixed = acacia_ecs::FixedTimestep::new();
    fixed.tick_count = (1_u64 << 32) + 37;
    fixed.delta_secs = 0.0;
    client.app.world.insert_resource(fixed);
    acacia_app::engine::TimeState::of_mut(&mut client.app.world.resource_mut::<acacia_app::Time>())
        .set_fixed_tick_count(999);

    client.send(replica, true, |ctx| {
        Player::send_apply(ctx, 11, vec![], vec![]).unwrap()
    });
    pump(&mut server, &mut client);

    assert_eq!(server.read(entity).context.unwrap().input_tick(), 37);
    assert_eq!(
        client.app.world.resource::<acacia_ecs::FixedTimestep>().tick_count,
        (1_u64 << 32) + 37
    );
}
