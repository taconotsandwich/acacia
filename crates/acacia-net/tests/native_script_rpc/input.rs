use super::*;
use acacia_net::NetError;
use acacia_net::replication::{NetworkInputAck, network_input_ack, set_network_owner};

fn acknowledgment(fixture: &Fixture, entity: Entity) -> Option<NetworkInputAck> {
    network_input_ack(&fixture.app.world, entity, ScriptTypeId::from_name(SCRIPT).value())
}

fn detach(fixture: &mut Fixture, entity: Entity) {
    acacia_script_host::teardown::detach_native_script(
        &mut fixture.app.world,
        &fixture.registry,
        entity,
        ScriptTypeId::from_name(SCRIPT),
    )
    .unwrap();
}

fn attach(fixture: &mut Fixture, entity: Entity) {
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        SCRIPT.into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    fixture.app.world.add_component(entity, pending);
    let report = attach_pending_native_scripts(&mut fixture.app.world, &fixture.registry);
    assert!(report.failures.is_empty());
    assert_eq!(report.attached, 1);
}

#[test]
fn unchanged_state_still_confirms_inputs_and_sequence_wrap() {
    let (mut server, mut client, entity, replica) = ready_pair();
    assert_eq!(acknowledgment(&client, replica), None);
    for step in [u64::from(u32::MAX), 1 << 32, (1 << 32) + 1] {
        let sequence = step as u32;
        client.at_fixed_step(step);
        client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
        pump(&mut server, &mut client);
        assert_eq!(server.read(entity).number, 15);
        assert_eq!(client.read(replica).number, 15);
        let ack = acknowledgment(&client, replica).unwrap();
        assert_eq!(ack.sequence, sequence);
        assert_eq!(ack.server_tick, 300);
        assert!(ack.snapshot_sequence > 1);
        client.send(replica, true, |ctx| {
            use acacia_net::replication::NetworkScriptExt;
            assert_eq!(ctx.network_input_ack::<Player>(), Some(ack));
        });
    }
}

#[test]
fn repeated_acknowledgment_in_one_callback_returns_conflict() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(9);
    client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
    pump(&mut server, &mut client);
    let received = server.read(entity);
    assert_eq!(received.acknowledgment, Some(Ok(())));
    assert_eq!(received.repeated_acknowledgment, Some(Err(NetError::Conflict)));
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 9);
}

#[test]
fn acknowledge_with_a_stale_tick_returns_conflict() {
    let (mut server, mut client, entity, replica) = ready_pair();
    // Both calls are sent in fixed step 9, so both carry input tick 9.
    client.at_fixed_step(9);
    client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).acknowledgment, Some(Ok(())));
    client.send(replica, true, |ctx| Player::send_input(ctx, 16).unwrap());
    pump(&mut server, &mut client);
    let received = server.read(entity);
    assert_eq!(received.number, 16);
    assert_eq!(received.acknowledgment, Some(Err(NetError::Conflict)));
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 9);
}

#[test]
fn input_receipt_waits_for_state_when_the_bridge_is_full() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(9);
    client.send(replica, true, |ctx| Player::send_input(ctx, 27).unwrap());
    client.app.update();
    transfer(&client, &server);
    let bridge = server.app.world.resource::<ReplicationBridgeSession>().clone();
    let mut fillers = 0;
    while bridge.enqueue_outbound(PEER, vec![0]).is_ok() {
        fillers += 1;
    }
    assert!(fillers > 0);
    server.app.update();
    assert_eq!(server.read(entity).number, 27);
    assert_eq!(client.read(replica).number, 0);
    assert_eq!(acknowledgment(&client, replica), None);
    for _ in 0..fillers {
        let mut bytes = vec![0; bridge.next_outbound_len().unwrap().unwrap()];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        assert_eq!(bytes, [0]);
        bridge.complete_outbound(lease.id, true).unwrap();
    }
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).number, 27);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 9);
}

#[test]
fn failed_callbacks_and_owner_changes_cannot_leave_input_receipts() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(4);
    client.send(replica, true, |ctx| Player::send_fail(ctx).unwrap());
    pump(&mut server, &mut client);
    assert!(server.app.world.is_alive(entity));
    assert_eq!(acknowledgment(&client, replica), None);

    client.at_fixed_step(5);
    client.send(replica, true, |ctx| Player::send_input(ctx, 32).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 5);
    set_network_owner(&mut server.app.world, entity, None).unwrap();
    pump(&mut server, &mut client);
    assert_eq!(acknowledgment(&client, replica), None);
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client);
    assert_eq!(acknowledgment(&client, replica), None);
    // A new owner session starts its own input progress, even at a lower step.
    client.at_fixed_step(0);
    client.send(replica, true, |ctx| Player::send_input(ctx, 33).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 0);
}

#[test]
fn input_acknowledgment_is_only_available_inside_a_received_owner_rpc() {
    use acacia_net::replication::NetworkScriptExt;
    let (mut server, mut client, entity, replica) = ready_pair();
    for (fixture, actor) in [(&mut server, entity), (&mut client, replica)] {
        fixture.send(actor, true, |ctx| {
            assert!(matches!(ctx.acknowledge_network_input(), Err(NetError::Transport(_))));
        });
    }
}

#[test]
fn predicted_input_is_acknowledged_once_and_duplicates_never_reach_the_handler() {
    let (mut server, mut client, entity, replica) = ready_pair();
    for (step, value, calls) in [(u64::from(u32::MAX), 11, 1), (1 << 32, 12, 2), ((1 << 32) + 1, 13, 3)] {
        let sequence = step as u32;
        client.at_fixed_step(step);
        client.send(replica, true, |ctx| Player::send_predicted_input(ctx, value).unwrap());
        pump(&mut server, &mut client);
        assert_eq!(server.read(entity).number, value);
        assert_eq!(server.read(entity).calls, calls);
        let ack = acknowledgment(&client, replica).unwrap();
        assert_eq!(ack.sequence, sequence);
        // A second send in the same step is a replay of its input tick.
        client.send(replica, true, |ctx| Player::send_predicted_input(ctx, 99).unwrap());
        pump(&mut server, &mut client);
        assert_eq!(server.read(entity).number, value);
        assert_eq!(server.read(entity).calls, calls);
        assert_eq!(acknowledgment(&client, replica).unwrap(), ack);
    }
    set_network_owner(&mut server.app.world, entity, None).unwrap();
    pump(&mut server, &mut client);
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client);
    client.at_fixed_step(0);
    client.send(replica, true, |ctx| Player::send_predicted_input(ctx, 14).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 14);
    assert_eq!(server.read(entity).calls, 4);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 0);
}

#[test]
fn coalesced_owner_transfer_invalidates_the_previous_input_receipt() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
    pump(&mut server, &mut client);
    assert!(acknowledgment(&client, replica).is_some());
    set_network_owner(&mut server.app.world, entity, None).unwrap();
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).number, 15);
    assert_eq!(acknowledgment(&client, replica), None);
}

#[test]
fn input_receipt_does_not_survive_local_script_replacement() {
    let (mut server, mut client, _, replica) = ready_pair();
    client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
    pump(&mut server, &mut client);
    assert!(acknowledgment(&client, replica).is_some());
    detach(&mut client, replica);
    assert_eq!(acknowledgment(&client, replica), None);
    attach(&mut client, replica);
    assert_eq!(acknowledgment(&client, replica), None);
}

#[test]
fn input_receipt_does_not_survive_a_script_attached_again_on_the_server() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(4);
    client.send(replica, true, |ctx| Player::send_input(ctx, 15).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 4);
    detach(&mut server, entity);
    attach(&mut server, entity);
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).number, 0);
    assert_eq!(acknowledgment(&client, replica), None);
    client.at_fixed_step(5);
    client.send(replica, true, |ctx| Player::send_input(ctx, 16).unwrap());
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).number, 16);
    assert_eq!(acknowledgment(&client, replica).unwrap().sequence, 5);
}
