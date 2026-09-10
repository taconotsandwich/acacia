use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::time::Duration;

use acacia_core::Resource;
use acacia_ecs::World;
use acacia_scripting_core::time::TimeResource;

use crate::core::{clock::Instant, net::ConnectionId};

use super::ecs_ir_wire::EcsIrClockSample;
use super::{EcsIrReplicationStatus, ReplicationBridgeRole, ReplicationBridgeSession};

const PROBE_INTERVAL: Duration = Duration::from_secs(1);
const SAMPLE_LIFETIME: Duration = Duration::from_secs(5);

/// A confirmed authority sample. All durations are seconds; tick is never extrapolated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkTime {
    pub server_tick: u64,
    pub server_elapsed: f64,
    pub fixed_delta_time: f64,
    pub round_trip_time: f64,
    pub sample_age: f64,
}

impl NetworkTime {
    /// Assumes symmetric transit time. Use the confirmed tick for authoritative ordering.
    pub fn estimated_server_elapsed(self) -> f64 {
        self.server_elapsed + self.round_trip_time * 0.5 + self.sample_age
    }
}

struct Sample {
    wire: EcsIrClockSample,
    received: Instant,
    round_trip: Duration,
}

#[derive(Default)]
struct PeerClock {
    pending: Option<(NonZeroU64, Instant)>,
    last_probe: Option<Instant>,
    sample: Option<Sample>,
}

/// Session-scoped clock observations shared by both script hosts.
#[derive(Default)]
pub struct NetworkClock {
    generation: Option<u64>,
    peers: HashMap<ConnectionId, PeerClock>,
    nonce: u64,
}

impl Resource for NetworkClock {}

impl NetworkClock {
    pub(crate) fn synchronize(&mut self, generation: u64, ready: &HashSet<ConnectionId>) {
        if self.generation != Some(generation) {
            self.peers.clear();
            self.generation = Some(generation);
        }
        self.peers.retain(|peer, _| ready.contains(peer));
    }

    pub(crate) fn next_probe(&mut self, peer: ConnectionId, now: Instant) -> Option<NonZeroU64> {
        let state = self.peers.entry(peer).or_default();
        if state
            .last_probe
            .is_some_and(|last| now.duration_since(last) < PROBE_INTERVAL)
        {
            return None;
        }
        self.nonce = self.nonce.checked_add(1)?;
        let nonce = NonZeroU64::new(self.nonce)?;
        state.last_probe = Some(now);
        state.pending = Some((nonce, now));
        Some(nonce)
    }

    pub(crate) fn receive(&mut self, peer: ConnectionId, wire: EcsIrClockSample, now: Instant) {
        let Some(state) = self.peers.get_mut(&peer) else {
            return;
        };
        let Some((nonce, sent)) = state.pending else {
            return;
        };
        if nonce != wire.nonce {
            return;
        }
        state.pending = None;
        let round_trip = now.duration_since(sent);
        if round_trip > SAMPLE_LIFETIME
            || state.sample.as_ref().is_some_and(|sample| {
                wire.tick < sample.wire.tick || wire.elapsed_nanos < sample.wire.elapsed_nanos
            })
        {
            return;
        }
        state.sample = Some(Sample {
            wire,
            received: now,
            round_trip,
        });
    }

    pub(crate) fn read(
        &self,
        generation: u64,
        peer: ConnectionId,
        now: Instant,
    ) -> Option<NetworkTime> {
        if self.generation != Some(generation) {
            return None;
        }
        let sample = self.peers.get(&peer)?.sample.as_ref()?;
        let age = now.duration_since(sample.received);
        if age > SAMPLE_LIFETIME {
            return None;
        }
        Some(NetworkTime {
            server_tick: sample.wire.tick,
            server_elapsed: Duration::from_nanos(sample.wire.elapsed_nanos).as_secs_f64(),
            fixed_delta_time: Duration::from_nanos(sample.wire.step_nanos.get()).as_secs_f64(),
            round_trip_time: sample.round_trip.as_secs_f64(),
            sample_age: age.as_secs_f64(),
        })
    }
}

pub(crate) fn authority_sample(time: &TimeResource, nonce: NonZeroU64) -> Option<EcsIrClockSample> {
    let elapsed = Duration::try_from_secs_f64(time.fixed_elapsed).ok()?;
    let step = Duration::try_from_secs_f64(f64::from(time.fixed_delta_time)).ok()?;
    Some(EcsIrClockSample {
        nonce,
        tick: time.fixed_frame_count,
        elapsed_nanos: u64::try_from(elapsed.as_nanos()).ok()?,
        step_nanos: NonZeroU64::new(u64::try_from(step.as_nanos()).ok()?)?,
    })
}

pub fn network_time(world: &World, peer: ConnectionId) -> Option<NetworkTime> {
    read_network_time(
        world
            .get_resource::<ReplicationBridgeSession>()
            .as_deref()?,
        world.get_resource::<EcsIrReplicationStatus>().as_deref(),
        world.get_resource::<NetworkClock>().as_deref(),
        world.get_resource::<TimeResource>().as_deref(),
        peer,
    )
}

pub(crate) fn read_network_time(
    bridge: &ReplicationBridgeSession,
    status: Option<&EcsIrReplicationStatus>,
    clock: Option<&NetworkClock>,
    local: Option<&TimeResource>,
    peer: ConnectionId,
) -> Option<NetworkTime> {
    let session = bridge.status();
    match session.role {
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host => {
            if peer.0 != 0 && !bridge.peers().contains(&peer) {
                return None;
            }
            let sample = authority_sample(local?, NonZeroU64::MIN)?;
            Some(NetworkTime {
                server_tick: sample.tick,
                server_elapsed: Duration::from_nanos(sample.elapsed_nanos).as_secs_f64(),
                fixed_delta_time: Duration::from_nanos(sample.step_nanos.get()).as_secs_f64(),
                round_trip_time: 0.0,
                sample_age: 0.0,
            })
        }
        ReplicationBridgeRole::Client if status?.current_peer_ready(bridge, peer) => {
            clock?.read(session.generation, peer, Instant::now())
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/network_clock.rs"]
mod tests;
