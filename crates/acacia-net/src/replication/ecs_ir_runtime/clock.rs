use acacia_ecs::World;
use acacia_scripting_core::time::TimeResource;

use crate::core::{clock::Instant, net::ConnectionId};
use crate::replication::ecs_ir_wire::EcsIrClockSample;
use crate::replication::network_clock::{NetworkClock, authority_sample};
use crate::replication::{EcsIrMessage, ReplicationBridgeRole, encode_ecs_ir_message};

use super::state::RuntimeResources;

pub(super) fn synchronize(world: &mut World, resources: &RuntimeResources) {
    if let Some(clock) = world.get_resource_mut::<NetworkClock>() {
        clock.synchronize(
            resources.bridge.status().generation,
            &resources.runtime.initial_state.hydrated,
        );
    }
}

pub(super) fn poll(world: &mut World, resources: &RuntimeResources) {
    synchronize(world, resources);
    if resources.runtime.role() != ReplicationBridgeRole::Client {
        return;
    }
    let Some(clock) = world.get_resource_mut::<NetworkClock>() else {
        return;
    };
    let now = Instant::now();
    for peer in &resources.runtime.initial_state.hydrated {
        if let Some(nonce) = clock.next_probe(*peer, now) {
            let bytes = encode_ecs_ir_message(&EcsIrMessage::ClockProbe(nonce))
                .expect("fixed-size clock probe");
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
        .get_resource::<TimeResource>()
        .and_then(|time| authority_sample(&time, nonce))
    else {
        return Ok(());
    };
    let bytes =
        encode_ecs_ir_message(&EcsIrMessage::ClockSample(sample)).expect("fixed-size clock sample");
    // Do not accumulate stale clock replies behind application traffic.
    let _ = resources.bridge.enqueue_outbound(peer, bytes);
    Ok(())
}

pub(super) fn receive(
    world: &mut World,
    resources: &RuntimeResources,
    peer: ConnectionId,
    sample: EcsIrClockSample,
) -> Result<(), String> {
    if !resources.runtime.initial_state.hydrated.contains(&peer) {
        return Err("clock sample arrived before initial state readiness".into());
    }
    if let Some(clock) = world.get_resource_mut::<NetworkClock>() {
        clock.receive(peer, sample, Instant::now());
    }
    Ok(())
}
