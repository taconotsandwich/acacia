use super::*;
use crate::replication::{ReplicationMessage, decode_replication_message, encode_replication_message};

fn sample(nonce: NonZeroU64) -> ClockSample {
    ClockSample {
        nonce,
        tick: 120,
        elapsed_nanos: 2_000_000_000,
        step_nanos: NonZeroU64::new(16_666_667).unwrap(),
    }
}

#[test]
fn observations_match_peer_nonce_and_session_and_expire() {
    let now = Instant::now();
    let peer = ConnectionId(7);
    let mut clock = NetworkClock::default();
    clock.synchronize(4, &HashSet::from([peer]));
    let nonce = clock.next_probe(peer, now).unwrap();
    assert!(clock.next_probe(peer, now).is_none());
    clock.receive(ConnectionId(8), sample(nonce), now);
    assert!(clock.read(4, peer, now).is_none());
    clock.receive(peer, sample(NonZeroU64::new(nonce.get() + 1).unwrap()), now);
    assert!(clock.read(4, peer, now).is_none());
    let received = now + Duration::from_millis(100);
    clock.receive(peer, sample(nonce), received);
    let time = clock.read(4, peer, received + Duration::from_millis(20)).unwrap();
    assert_eq!(time.server_tick, 120);
    assert_eq!(time.server_elapsed, 2.0);
    assert_eq!(time.round_trip_time, 0.1);
    assert!((time.estimated_server_elapsed() - 2.07).abs() < 1e-9);
    assert!(clock.read(5, peer, received).is_none());
    assert!(clock.read(4, peer, received + Duration::from_secs(6)).is_none());
    clock.synchronize(4, &HashSet::new());
    assert!(clock.read(4, peer, received).is_none());
    clock.synchronize(5, &HashSet::from([peer]));
    let next = clock.next_probe(peer, received).unwrap();
    assert_ne!(next, nonce);
    clock.receive(peer, sample(nonce), received);
    assert!(clock.read(5, peer, received).is_none());
}

#[test]
fn delayed_and_regressing_samples_do_not_replace_confirmed_time() {
    let now = Instant::now();
    let peer = ConnectionId(7);
    let mut clock = NetworkClock::default();
    clock.synchronize(1, &HashSet::from([peer]));
    let first = clock.next_probe(peer, now).unwrap();
    clock.receive(peer, sample(first), now);
    let later = now + Duration::from_secs(1);
    let second = clock.next_probe(peer, later).unwrap();
    let mut regression = sample(second);
    regression.tick -= 1;
    clock.receive(peer, regression, later);
    assert_eq!(clock.read(1, peer, later).unwrap().server_tick, 120);
    let third = clock.next_probe(peer, later + Duration::from_secs(1)).unwrap();
    clock.receive(peer, sample(third), later + Duration::from_secs(8));
    assert!(clock.read(1, peer, later + Duration::from_secs(8)).is_none());
}

#[test]
fn clock_wire_rejects_truncation_zero_nonce_and_zero_step() {
    for message in [
        ReplicationMessage::ClockProbe(NonZeroU64::MIN),
        ReplicationMessage::ClockSample(sample(NonZeroU64::MIN)),
    ] {
        let bytes = encode_replication_message(&message).unwrap();
        assert_eq!(decode_replication_message(&bytes).unwrap(), message);
        for end in 0..bytes.len() {
            assert!(decode_replication_message(&bytes[..end]).is_err());
        }
        let mut invalid = bytes.clone();
        invalid[8..16].fill(0);
        assert!(decode_replication_message(&invalid).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_replication_message(&trailing).is_err());
    }
    let mut bytes = encode_replication_message(&ReplicationMessage::ClockSample(sample(NonZeroU64::MIN))).unwrap();
    bytes[32..40].fill(0);
    assert!(decode_replication_message(&bytes).is_err());
}

#[test]
fn authority_clock_uses_fixed_simulation_time_and_rejects_invalid_steps() {
    let mut world = World::new();
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(SessionRole::Server, 1).unwrap();
    world.insert_resource(bridge.clone());
    let mut time = acacia_app::engine::TimeState::new().into_time();
    {
        let state = acacia_app::engine::TimeState::of_mut(&mut time);
        state.set_fixed_tick_count(12);
        state.set_fixed_elapsed_secs(0.25);
        state.set_fixed_delta_secs(0.02);
    }
    world.insert_resource(time);
    let sample = network_time(&world, ConnectionId(0)).unwrap();
    assert_eq!(sample.server_tick, 12);
    assert_eq!(sample.server_elapsed, 0.25);
    assert_eq!(sample.round_trip_time, 0.0);
    assert!(network_time(&world, ConnectionId(7)).is_none());
    bridge.connect_peer(ConnectionId(7)).unwrap();
    assert!(network_time(&world, ConnectionId(7)).is_some());
    for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut invalid_time = acacia_app::engine::TimeState::new().into_time();
        {
            let state = acacia_app::engine::TimeState::of_mut(&mut invalid_time);
            state.set_fixed_tick_count(12);
            state.set_fixed_elapsed_secs(0.25);
            state.set_fixed_delta_secs(invalid);
        }
        assert!(authority_sample(&invalid_time, NonZeroU64::MIN).is_none());
    }
    bridge.transition(SessionRole::Offline, 2).unwrap();
    assert!(network_time(&world, ConnectionId(0)).is_none());
}
