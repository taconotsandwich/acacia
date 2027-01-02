use super::*;
use crate::replication::{NetworkClock, network_time};
use acacia_app::engine::TimeState;

#[test]
fn runtime_samples_authority_after_readiness_and_drops_disconnected_clock() {
    let mut server = empty_metadata_app(SessionRole::Server);
    let mut client = empty_metadata_app(SessionRole::Client);
    let mut server_time = acacia_app::engine::TimeState::new().into_time();
    let state = TimeState::of_mut(&mut server_time);
    state.set_fixed_tick_count(300);
    state.set_fixed_elapsed_secs(5.0);
    server.world.insert_resource(server_time);
    let mut client_time = acacia_app::engine::TimeState::new().into_time();
    let state = TimeState::of_mut(&mut client_time);
    state.set_fixed_tick_count(2);
    state.set_fixed_elapsed_secs(0.03);
    client.world.insert_resource(client_time);
    assert!(network_time(&client.world, ConnectionId(7)).is_none());
    for _ in 0..4 {
        replication_apply(&mut server.world);
        replication_emit(&mut server.world);
        readiness::transfer(&server, &client);
        replication_apply(&mut client.world);
        replication_emit(&mut client.world);
        readiness::transfer(&client, &server);
    }
    replication_apply(&mut client.world);
    let time = network_time(&client.world, ConnectionId(7)).unwrap();
    assert_eq!(time.server_tick, 300);
    assert_eq!(time.server_elapsed, 5.0);
    assert!(time.round_trip_time >= 0.0);
    assert!(time.sample_age >= 0.0);
    assert_eq!(client.world.resource::<ReplicationStatus>().terminal_disconnects(), 0);
    let bridge = client.world.resource::<ReplicationBridgeSession>().clone();
    bridge.disconnect_peer(ConnectionId(7));
    assert!(network_time(&client.world, ConnectionId(7)).is_none());
    replication_apply(&mut client.world);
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
            SessionRole::Server,
            ReplicationMessage::ClockProbe(std::num::NonZeroU64::MIN),
        ),
        (
            SessionRole::Client,
            ReplicationMessage::ClockSample(crate::replication::wire::ClockSample {
                nonce: std::num::NonZeroU64::MIN,
                tick: 1,
                elapsed_nanos: 10,
                step_nanos: std::num::NonZeroU64::MIN,
            }),
        ),
    ] {
        let mut app = empty_metadata_app(role);
        replication_apply(&mut app.world);
        app.world
            .resource::<ReplicationBridgeSession>()
            .push_inbound(ConnectionId(7), &encode_replication_message(&message).unwrap())
            .unwrap();
        replication_apply(&mut app.world);
        assert_eq!(app.world.resource::<ReplicationStatus>().terminal_disconnects(), 1);
        assert!(network_time(&app.world, ConnectionId(7)).is_none());
    }
}
