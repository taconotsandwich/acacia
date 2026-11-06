use super::*;
use crate::replication::{NetworkClock, network_time};
use acacia_scripting_core::time::TimeResource;

#[test]
fn runtime_samples_authority_after_readiness_and_drops_disconnected_clock() {
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    server.world.insert_resource(TimeResource {
        fixed_tick_count: 300,
        fixed_elapsed: 5.0,
        ..Default::default()
    });
    client.world.insert_resource(TimeResource {
        fixed_tick_count: 2,
        fixed_elapsed: 0.03,
        ..Default::default()
    });
    assert!(network_time(&client.world, ConnectionId(7)).is_none());
    for _ in 0..4 {
        ecs_ir_apply(&mut server.world);
        ecs_ir_emit(&mut server.world);
        readiness::transfer(&server, &client);
        ecs_ir_apply(&mut client.world);
        ecs_ir_emit(&mut client.world);
        readiness::transfer(&client, &server);
    }
    ecs_ir_apply(&mut client.world);
    let time = network_time(&client.world, ConnectionId(7)).unwrap();
    assert_eq!(time.server_tick, 300);
    assert_eq!(time.server_elapsed, 5.0);
    assert!(time.round_trip_time >= 0.0);
    assert!(time.sample_age >= 0.0);
    assert_eq!(
        client
            .world
            .resource::<EcsIrReplicationStatus>()
            .terminal_disconnects(),
        0
    );
    let bridge = client.world.resource::<ReplicationBridgeSession>().clone();
    bridge.disconnect_peer(ConnectionId(7));
    assert!(network_time(&client.world, ConnectionId(7)).is_none());
    ecs_ir_apply(&mut client.world);
    assert!(
        client
            .world
            .resource::<NetworkClock>()
            .read(1, ConnectionId(7), crate::core::clock::Instant::now())
            .is_none()
    );
}

#[test]
fn runtime_rejects_clock_traffic_before_initial_readiness() {
    for (role, message) in [
        (
            ReplicationBridgeRole::Server,
            EcsIrMessage::ClockProbe(std::num::NonZeroU64::MIN),
        ),
        (
            ReplicationBridgeRole::Client,
            EcsIrMessage::ClockSample(crate::replication::ecs_ir_wire::EcsIrClockSample {
                nonce: std::num::NonZeroU64::MIN,
                tick: 1,
                elapsed_nanos: 10,
                step_nanos: std::num::NonZeroU64::MIN,
            }),
        ),
    ] {
        let mut app = empty_metadata_app(role);
        ecs_ir_apply(&mut app.world);
        app.world
            .resource::<ReplicationBridgeSession>()
            .push_inbound(ConnectionId(7), &encode_ecs_ir_message(&message).unwrap())
            .unwrap();
        ecs_ir_apply(&mut app.world);
        assert_eq!(
            app.world
                .resource::<EcsIrReplicationStatus>()
                .terminal_disconnects(),
            1
        );
        assert!(network_time(&app.world, ConnectionId(7)).is_none());
    }
}
