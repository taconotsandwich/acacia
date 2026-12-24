use acacia_app::Time;
use acacia_ecs::World;

use crate::core::net::SessionRole;
use crate::core::{clock::Instant, net::ConnectionId};
use crate::replication::network_clock::{NetworkClock, authority_sample};
use crate::replication::wire::ClockSample;
use crate::replication::{ReplicationMessage, encode_replication_message};

use super::state::RuntimeResources;

pub(super) fn synchronize(world: &mut World, resources: &RuntimeResources) {
    if let Some(mut clock) = world.get_resource_mut::<NetworkClock>() {
        clock.synchronize(
            resources.bridge.status().generation,
            &resources.runtime.initial_state.hydrated,
        );
    }
}

pub(super) fn poll(world: &mut World, resources: &RuntimeResources) {
    synchronize(world, resources);
    if resources.runtime.role() != SessionRole::Client {
        return;
    }
    let Some(mut clock) = world.get_resource_mut::<NetworkClock>() else {
        return;
    };
    let now = Instant::now();
    for peer in &resources.runtime.initial_state.hydrated {
        if let Some(nonce) = clock.next_probe(*peer, now) {
            let bytes =
                encode_replication_message(&ReplicationMessage::ClockProbe(nonce)).expect("fixed-size clock probe");
            // Probes are expendable; a full bridge retries on the next interval.
            let _ = resources.bridge.enqueue_outbound(*peer, bytes);
        }
    }
}

pub(super) fn respond(
    world: &World,
    resources: &RuntimeResources,
    peer: ConnectionId,
    nonce: std::num::NonZeroU64,
) -> Result<(), String> {
    if !resources.runtime.initial_state.hydrated.contains(&peer) {
        return Err("clock probe arrived before initial state readiness".into());
    }
    let Some(sample) = world
        .get_resource::<Time>()
        .and_then(|time| authority_sample(&time, nonce))
    else {
        return Ok(());
    };
    let bytes = encode_replication_message(&ReplicationMessage::ClockSample(sample)).expect("fixed-size clock sample");
    // Do not accumulate stale clock replies behind application traffic.
    let _ = resources.bridge.enqueue_outbound(peer, bytes);
    Ok(())
}

pub(super) fn receive(
    world: &mut World,
    resources: &RuntimeResources,
    peer: ConnectionId,
    sample: ClockSample,
) -> Result<(), String> {
    if !resources.runtime.initial_state.hydrated.contains(&peer) {
        return Err("clock sample arrived before initial state readiness".into());
    }
    if let Some(mut clock) = world.get_resource_mut::<NetworkClock>() {
        clock.receive(peer, sample, Instant::now());
    }
    Ok(())
}
