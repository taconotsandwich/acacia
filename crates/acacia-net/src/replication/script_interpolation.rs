use std::collections::{HashMap, HashSet, VecDeque};

use super::script::LocalSnapshotBatch;
use super::script_state::{ScriptState, interpolate_fields, schema_identity};
use super::{
    EcsIrReplicationStatus, NetworkEntityId, NetworkEntityMappings, ReplicationBridgeSession, network_identity,
    network_time,
};
use crate::core::net::{ConnectionId, SessionRole};
use crate::interpolation::InterpolationConfig;
use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_script_fields::field_map::FieldBlobEntry;

const MAX_TRACKS: usize = 16_384;
const MAX_SAMPLES: usize = 32;
const MAX_BUFFERED_BYTES: usize = 8 * 1024 * 1024;

struct Sample {
    elapsed: f64,
    values: Vec<u8>,
}

struct Track {
    entity: Entity,
    script: u64,
    network: NetworkEntityId,
    peer: ConnectionId,
    owner: Option<ConnectionId>,
    owned: bool,
    storage: u64,
    schema: (u64, u64),
    samples: VecDeque<Sample>,
}

impl Track {
    fn bytes(&self) -> usize {
        self.samples.iter().map(|sample| sample.values.len()).sum()
    }

    fn matches(&self, world: &World, state: &ScriptState) -> bool {
        state.storage_identity() == self.storage
            && state.schema_identity() == self.schema
            && network_identity(world, self.entity).is_some_and(|identity| {
                identity.network_entity_id() == Some(self.network) && identity.owner == self.owner
            })
    }

    fn restore(&self, world: &mut World) {
        let Some(latest) = self.samples.back() else {
            return;
        };
        let Ok(mut state) = ScriptState::capture(world, self.entity, self.script) else {
            return;
        };
        if state.storage_identity() != self.storage || state.schema_identity() != self.schema {
            return;
        }
        if state.interpolate(&latest.values, &latest.values, 1.0, self.owned) == Ok(true)
            && let Err(error) = state.apply(world)
        {
            tracing::warn!(%error, "could not restore authoritative interpolation state");
        }
    }

    fn sample(&mut self, target: f64, state: &mut ScriptState) -> Result<bool, String> {
        while self.samples.len() > 2 && self.samples[1].elapsed <= target {
            self.samples.pop_front();
        }
        let Some(first) = self.samples.front() else {
            return Ok(false);
        };
        let second = self.samples.get(1).unwrap_or(first);
        let alpha = if target <= first.elapsed {
            0.0
        } else if target >= second.elapsed {
            1.0
        } else {
            (target - first.elapsed) / (second.elapsed - first.elapsed)
        };
        state.interpolate(&first.values, &second.values, alpha, self.owned)
    }
}

#[derive(Default)]
pub(crate) struct ScriptInterpolation {
    generation: Option<u64>,
    tracks: HashMap<(Entity, u64), Track>,
    render_times: HashMap<ConnectionId, f64>,
    bytes: usize,
}
impl Resource for ScriptInterpolation {}

impl ScriptInterpolation {
    pub(crate) fn clear_peer(&mut self, peer: ConnectionId) {
        self.tracks.retain(|_, track| track.peer != peer);
        self.render_times.remove(&peer);
        self.bytes = self.tracks.values().map(Track::bytes).sum();
    }

    pub(crate) fn clear(&mut self) {
        self.tracks.clear();
        self.render_times.clear();
        self.bytes = 0;
        self.generation = None;
    }

    /// Puts the last received values of a script's interpolated fields into
    /// `fixed`, where the script holds the blended ones it shows.
    pub(crate) fn write_received(
        &self,
        entity: Entity,
        metadata: &FieldBlobEntry,
        fixed: &mut [u8],
    ) -> Result<(), String> {
        let Some(track) = self.tracks.get(&(entity, metadata.type_id)) else {
            return Ok(());
        };
        if track.schema != schema_identity(metadata) {
            return Ok(());
        }
        if let Some(latest) = track.samples.back() {
            interpolate_fields(metadata, fixed, &latest.values, &latest.values, 1.0, track.owned)?;
        }
        Ok(())
    }

    fn synchronize(&mut self, generation: u64) {
        if self.generation != Some(generation) {
            self.clear();
            self.generation = Some(generation);
        }
    }

    fn remove(&mut self, key: (Entity, u64)) {
        if let Some(track) = self.tracks.remove(&key) {
            self.bytes -= track.bytes();
        }
    }
}

pub(crate) fn applied_snapshot(world: &mut World, peer: ConnectionId, batch: &LocalSnapshotBatch<'_>) {
    let Some(session) = world
        .get_resource::<ReplicationBridgeSession>()
        .map(|bridge| bridge.status())
    else {
        return;
    };
    if session.role != SessionRole::Client {
        return;
    }
    let Some(mut interpolation) = world.remove_resource::<ScriptInterpolation>() else {
        return;
    };
    interpolation.synchronize(session.generation);
    let invalid = interpolation
        .tracks
        .iter()
        .filter_map(|(key, track)| {
            if track.peer != peer {
                return None;
            }
            let removed = batch.despawns().binary_search(&track.network).is_ok()
                || batch
                    .removed_scripts()
                    .iter()
                    .any(|key| key.entity() == track.network && key.script_type_id() == track.script)
                || batch
                    .owners()
                    .iter()
                    .any(|owner| owner.entity() == track.network && owner.owner() != track.owner);
            removed.then_some(*key)
        })
        .collect::<Vec<_>>();
    for key in invalid {
        let track = interpolation.tracks.get(&key).unwrap();
        let tracked = (track.network, track.script);
        let replaced = batch
            .script_keys()
            .binary_search_by_key(&tracked, |key| (key.entity(), key.script_type_id()));
        if replaced.is_err() {
            track.restore(world);
        }
        interpolation.remove(key);
    }
    for applied in batch.script_keys() {
        let Some(entity) = world
            .get_resource::<NetworkEntityMappings>()
            .and_then(|mappings| mappings.resolve(peer, applied.entity()))
        else {
            continue;
        };
        let script = applied.script_type_id();
        let key = (entity, script);
        let Some(identity) = network_identity(world, entity) else {
            continue;
        };
        let owned = session.local_client_id.is_some() && identity.owner == session.local_client_id;
        let Ok(state) = ScriptState::capture(world, entity, script) else {
            continue;
        };
        let Ok(values) = state.interpolation_sample(owned) else {
            continue;
        };
        if values.is_empty() {
            interpolation.remove(key);
            continue;
        }
        if interpolation
            .tracks
            .get(&key)
            .is_some_and(|track| !track.matches(world, &state) || track.owned != owned || track.peer != peer)
        {
            interpolation.remove(key);
        }
        if !interpolation.tracks.contains_key(&key) && interpolation.tracks.len() >= MAX_TRACKS {
            continue;
        }
        let Some(network) = identity.network_entity_id() else {
            continue;
        };
        let track = interpolation.tracks.entry(key).or_insert_with(|| Track {
            entity,
            script,
            network,
            peer,
            owner: identity.owner,
            owned,
            storage: state.storage_identity(),
            schema: state.schema_identity(),
            samples: VecDeque::new(),
        });
        interpolation.bytes -= track.bytes();
        let elapsed = batch.time().elapsed();
        if track.samples.back().is_some_and(|sample| sample.elapsed == elapsed) {
            track.samples.pop_back();
        }
        while track.samples.len() >= MAX_SAMPLES {
            track.samples.pop_front();
        }
        track.samples.push_back(Sample { elapsed, values });
        interpolation.bytes += track.bytes();
        if interpolation.bytes > MAX_BUFFERED_BYTES {
            interpolation.remove(key);
            tracing::debug!("script interpolation storage limit reached");
        }
    }
    world.insert_resource(interpolation);
}

pub(crate) fn run(world: &mut World) {
    let Some(bridge) = world
        .get_resource::<ReplicationBridgeSession>()
        .map(|bridge| bridge.clone())
    else {
        return;
    };
    let session = bridge.status();
    let Some(mut interpolation) = world.remove_resource::<ScriptInterpolation>() else {
        return;
    };
    if session.role != SessionRole::Client {
        interpolation.clear();
        world.insert_resource(interpolation);
        return;
    }
    interpolation.synchronize(session.generation);
    let peers = bridge.peers().into_iter().collect::<HashSet<_>>();
    interpolation.render_times.retain(|peer, _| peers.contains(peer));
    let delay = world
        .get_resource::<InterpolationConfig>()
        .map_or(1, |config| config.interpolation_delay);
    let targets = peers
        .iter()
        .filter_map(|peer| {
            let time = network_time(world, *peer)?;
            let target = (time.estimated_server_elapsed() - time.fixed_delta_time * f64::from(delay)).max(0.0);
            let previous = interpolation.render_times.entry(*peer).or_insert(target);
            *previous = previous.max(target);
            Some((*peer, *previous))
        })
        .collect::<HashMap<_, _>>();
    interpolation.tracks.retain(|_, track| {
        if !peers.contains(&track.peer) {
            return false;
        }
        let Ok(mut state) = ScriptState::capture(world, track.entity, track.script) else {
            return false;
        };
        if !track.matches(world, &state) {
            return false;
        }
        let owned = session.local_client_id.is_some() && track.owner == session.local_client_id;
        if owned != track.owned {
            track.restore(world);
            return false;
        }
        if world
            .get_resource::<EcsIrReplicationStatus>()
            .is_none_or(|status| !status.current_peer_ready(&bridge, track.peer))
        {
            return true;
        }
        let Some(target) = targets.get(&track.peer) else {
            return true;
        };
        let result = track.sample(*target, &mut state);
        let result = match result {
            Ok(true) => state.apply(world),
            Ok(false) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            track.restore(world);
            tracing::warn!(%error, "script interpolation failed");
            return false;
        }
        true
    });
    interpolation.bytes = interpolation.tracks.values().map(Track::bytes).sum();
    world.insert_resource(interpolation);
}
