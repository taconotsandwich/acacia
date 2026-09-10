use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_core::Resource;
use acacia_ecs::{ChangeReader, World};
use acacia_scripting_core::ScriptMutationBatch;

use crate::core::net::ConnectionId;

use super::super::bridge::{
    ReplicationBridgeRole, ReplicationBridgeSession, MAX_REPLICATION_BRIDGE_PEERS,
};
use super::super::entity::{NetworkEntityRegistry, MAX_ACTIVE_NETWORK_ENTITIES};
use super::super::script::ScriptReplicationCatalog;
use super::baseline::{PeerBaseline, SnapshotMaterializationCache};
#[cfg(feature = "native-script-replication")]
use super::current::collect_native_dirty_scripts;
use super::current::{collect_current_scripts, collect_dirty_scripts};
use super::emission::emit_peer;
use super::errors::EcsIrServerError;
use super::membership::{
    desired_peer_membership, peer_interest_source, ServerEmitWork, ServerMembershipCache,
};
use super::references::ServerReferenceIdentities;
use super::report::{
    global_bridge_backpressure, peer_emission_error_disposition, projected_replacement_count,
    rotate_ready_peers, EcsIrServerEmission, EcsIrServerPeerFailure, PeerEmission,
    PeerEmissionErrorDisposition,
};
use super::{
    MAX_ECS_IR_SERVER_RETAINED_ENTITIES, MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS,
    MAX_ECS_IR_SERVER_SCRIPTS,
};

#[derive(Default)]
pub struct EcsIrServerReplication {
    pub(super) bridge_generation: Option<u64>,
    pub(super) registration_revision: Option<u64>,
    pub(super) schema_digest: Option<u128>,
    pub(super) registry_instance: Option<u64>,
    pub(super) peers: HashMap<ConnectionId, PeerBaseline>,
    pub(super) retained_entities: usize,
    pub(super) retained_script_fingerprints: usize,
    pub(super) ready_peer_cursor: Option<ConnectionId>,
    pub(super) reference_identities: ServerReferenceIdentities,
    pub(super) membership: ServerMembershipCache,
    native_changes: ChangeReader,
    #[cfg(test)]
    pub(super) last_emit_work: ServerEmitWork,
}

impl Resource for EcsIrServerReplication {}

impl EcsIrServerReplication {
    pub fn new() -> Self {
        Self::default()
    }

    fn record_emit_work(&mut self, work: ServerEmitWork) {
        #[cfg(test)]
        {
            self.last_emit_work = work;
        }
        #[cfg(not(test))]
        {
            let _ = work;
        }
    }

    fn clear_peer_baselines(&mut self) {
        self.peers.clear();
        self.retained_entities = 0;
        self.retained_script_fingerprints = 0;
    }

    fn recompute_retained_counts(&mut self) {
        self.retained_entities = self
            .peers
            .values()
            .map(|baseline| baseline.known_entities.len())
            .sum();
        self.retained_script_fingerprints = self
            .peers
            .values()
            .map(|baseline| baseline.script_fingerprints.len())
            .sum();
    }

    pub(super) fn preflight_peer_baseline(
        &self,
        peer: ConnectionId,
        baseline: &PeerBaseline,
        target_entities: usize,
        target_scripts: usize,
    ) -> Result<(), EcsIrServerError> {
        if target_entities > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(EcsIrServerError::PeerEntityBaselineLimit);
        }
        if target_scripts > MAX_ECS_IR_SERVER_SCRIPTS {
            return Err(EcsIrServerError::PeerScriptBaselineLimit);
        }
        let projected_entities = projected_replacement_count(
            self.retained_entities,
            baseline.known_entities.len(),
            target_entities,
        )?;
        if projected_entities > MAX_ECS_IR_SERVER_RETAINED_ENTITIES {
            return Err(EcsIrServerError::AggregatePeerEntityBaselineLimit {
                peer,
                projected: projected_entities,
                limit: MAX_ECS_IR_SERVER_RETAINED_ENTITIES,
            });
        }
        let projected_scripts = projected_replacement_count(
            self.retained_script_fingerprints,
            baseline.script_fingerprints.len(),
            target_scripts,
        )?;
        if projected_scripts > MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS {
            return Err(EcsIrServerError::AggregatePeerScriptBaselineLimit {
                peer,
                projected: projected_scripts,
                limit: MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS,
            });
        }
        Ok(())
    }

    fn replace_retained_counts(
        &mut self,
        entities_before: usize,
        scripts_before: usize,
        baseline: &PeerBaseline,
    ) {
        self.retained_entities = self
            .retained_entities
            .checked_sub(entities_before)
            .and_then(|count| count.checked_add(baseline.known_entities.len()))
            .expect("server entity baseline accounting remains within its preflighted limit");
        self.retained_script_fingerprints = self
            .retained_script_fingerprints
            .checked_sub(scripts_before)
            .and_then(|count| count.checked_add(baseline.script_fingerprints.len()))
            .expect("server script baseline accounting remains within its preflighted limit");
    }

    pub fn emit(
        &mut self,
        world: &mut World,
        catalog: &ScriptReplicationCatalog,
        ready_peers: &[ConnectionId],
        bridge: &ReplicationBridgeSession,
        mutations: &ScriptMutationBatch,
    ) -> Result<EcsIrServerEmission, EcsIrServerError> {
        self.record_emit_work(ServerEmitWork::default());
        let mut work = ServerEmitWork::default();
        let registry_instance = world
            .get_resource::<NetworkEntityRegistry>()
            .ok_or(EcsIrServerError::MissingResource("NetworkEntityRegistry"))?
            .instance();
        let ready_peers = self.prepare_context(catalog, ready_peers, bridge, registry_instance)?;
        let current = collect_current_scripts(world, catalog)?;
        super::super::input_progress::synchronize_server(world, bridge);
        let membership_revision = self.membership.reconcile(&current, &mut work)?;
        self.reference_identities.reconcile(world, &current);
        if ready_peers.is_empty() {
            self.record_emit_work(work);
            return Ok(EcsIrServerEmission::reconciled_empty());
        }

        let mut dirty = collect_dirty_scripts(mutations, catalog, &current)?;
        if let Some(inputs) = world.get_resource::<super::super::ScriptInputProgress>() {
            dirty.extend(
                inputs
                    .server
                    .keys()
                    .filter(|key| current.scripts.contains_key(key))
                    .copied(),
            );
        }
        for baseline in self.peers.values() {
            dirty.extend(
                baseline
                    .script_fingerprints
                    .iter()
                    .filter_map(|(key, fingerprint)| {
                        (fingerprint.input_ack.is_some()
                            && current.scripts.contains_key(key)
                            && world
                                .get_resource::<super::super::ScriptInputProgress>()
                                .is_none_or(|inputs| !inputs.server.contains_key(key)))
                        .then_some(*key)
                    }),
            );
        }
        let native_read = world.change_read(&self.native_changes);
        #[cfg(feature = "native-script-replication")]
        let dirty = {
            let mut dirty = dirty;
            collect_native_dirty_scripts(world, native_read, &current, &mut dirty);
            dirty
        };
        let mut snapshot_cache = SnapshotMaterializationCache::new();
        let mut retained_chunks = 0usize;
        let mut retained_bytes = 0usize;
        let mut blocked_peers = Vec::new();
        let mut terminal_failures = Vec::new();
        let mut global_backpressure = None;

        let ordered_peers = rotate_ready_peers(&ready_peers, self.ready_peer_cursor);
        for peer in ordered_peers {
            let mut baseline = self.peers.remove(&peer).unwrap_or_default();
            let interest_source = peer_interest_source(world, peer);
            let peer_current = baseline.fully_emitted_membership_revision
                == Some(membership_revision)
                && baseline.fully_emitted_interest_source == Some(interest_source)
                && interest_source.is_stable();
            if peer_current
                && baseline.initialized
                && dirty.is_empty()
                && !mutations.full_resync_required
                && baseline
                    .known_entities
                    .iter()
                    .all(|id| baseline.owners.get(id) == current.owners.get(id))
            {
                work.fast_path_peers += 1;
                self.peers.insert(peer, baseline);
                self.ready_peer_cursor = Some(peer);
                continue;
            }

            let desired = (!peer_current)
                .then(|| desired_peer_membership(world, peer, &current, interest_source));
            let entities_before = baseline.known_entities.len();
            let scripts_before = baseline.script_fingerprints.len();
            let target_entities = desired
                .as_ref()
                .map_or(entities_before, |desired| desired.entities.len());
            let target_scripts = desired
                .as_ref()
                .map_or(scripts_before, |desired| desired.scripts.len());
            if let Err(error) =
                self.preflight_peer_baseline(peer, &baseline, target_entities, target_scripts)
            {
                self.peers.insert(peer, baseline);
                match peer_emission_error_disposition(&error) {
                    PeerEmissionErrorDisposition::Resumable => blocked_peers.push(peer),
                    PeerEmissionErrorDisposition::Terminal => {
                        let removed = self.remove_peer(peer);
                        debug_assert!(removed, "terminal peer baseline was just reinserted");
                        terminal_failures.push(EcsIrServerPeerFailure { peer, error });
                    }
                    PeerEmissionErrorDisposition::Global => {
                        if let Some(source) = global_bridge_backpressure(&error) {
                            global_backpressure = Some(source);
                            break;
                        }
                        work.snapshot_materializations = snapshot_cache.materializations;
                        self.record_emit_work(work);
                        return Err(error);
                    }
                }
                continue;
            }
            let retained_before = baseline.last_retained_sequence;
            let mut report = PeerEmission {
                chunks: 0,
                bytes: 0,
            };
            let result = emit_peer(
                peer,
                &mut baseline,
                world,
                catalog,
                &current,
                &self.membership,
                peer_current,
                desired.as_ref(),
                membership_revision,
                interest_source,
                &dirty,
                mutations.full_resync_required,
                &mut snapshot_cache,
                &mut self.reference_identities,
                bridge,
                &mut work,
                &mut report,
            );
            let retained_progress = baseline.last_retained_sequence != retained_before;
            self.replace_retained_counts(entities_before, scripts_before, &baseline);
            self.peers.insert(peer, baseline);
            retained_chunks = retained_chunks
                .checked_add(report.chunks)
                .ok_or(EcsIrServerError::CounterOverflow)?;
            retained_bytes = retained_bytes
                .checked_add(report.bytes)
                .ok_or(EcsIrServerError::CounterOverflow)?;
            match result {
                Ok(()) => {
                    self.ready_peer_cursor = Some(peer);
                }
                Err(error) => {
                    if retained_progress {
                        self.ready_peer_cursor = Some(peer);
                    }
                    match peer_emission_error_disposition(&error) {
                        PeerEmissionErrorDisposition::Resumable => blocked_peers.push(peer),
                        PeerEmissionErrorDisposition::Terminal => {
                            let removed = self.remove_peer(peer);
                            debug_assert!(removed, "terminal peer baseline was just reinserted");
                            terminal_failures.push(EcsIrServerPeerFailure { peer, error });
                        }
                        PeerEmissionErrorDisposition::Global => {
                            if let Some(source) = global_bridge_backpressure(&error) {
                                global_backpressure = Some(source);
                                break;
                            }
                            work.snapshot_materializations = snapshot_cache.materializations;
                            self.record_emit_work(work);
                            return Err(error);
                        }
                    }
                }
            }
        }

        work.snapshot_materializations = snapshot_cache.materializations;
        self.record_emit_work(work);

        if blocked_peers.is_empty() && global_backpressure.is_none() {
            self.native_changes.commit(native_read);
        }

        Ok(EcsIrServerEmission {
            ready_peers,
            retained_chunks,
            retained_bytes,
            journal_covered: blocked_peers.is_empty() && global_backpressure.is_none(),
            blocked_peers,
            terminal_failures,
            global_backpressure,
        })
    }

    pub fn acknowledge(
        &mut self,
        peer: ConnectionId,
        sequence: NonZeroU64,
    ) -> Result<bool, EcsIrServerError> {
        let baseline = self
            .peers
            .get_mut(&peer)
            .ok_or(EcsIrServerError::UnknownPeer { peer })?;
        let retained = baseline
            .last_retained_sequence
            .ok_or(EcsIrServerError::AckBeforeSnapshot { peer })?;
        if sequence > retained {
            return Err(EcsIrServerError::AckBeyondRetained {
                peer,
                retained,
                received: sequence,
            });
        }
        if baseline
            .last_acknowledged_sequence
            .is_some_and(|acknowledged| sequence <= acknowledged)
        {
            return Ok(false);
        }
        baseline.last_acknowledged_sequence = Some(sequence);
        Ok(true)
    }

    pub fn remove_peer(&mut self, peer: ConnectionId) -> bool {
        let Some(baseline) = self.peers.remove(&peer) else {
            return false;
        };
        self.retained_entities -= baseline.known_entities.len();
        self.retained_script_fingerprints -= baseline.script_fingerprints.len();
        true
    }

    pub fn reset(&mut self) {
        self.bridge_generation = None;
        self.registration_revision = None;
        self.schema_digest = None;
        self.registry_instance = None;
        self.clear_peer_baselines();
        self.ready_peer_cursor = None;
        self.reference_identities.clear();
        self.membership.clear();
        self.native_changes = ChangeReader::from_start();
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    pub fn last_retained_sequence(&self, peer: ConnectionId) -> Option<NonZeroU64> {
        self.peers
            .get(&peer)
            .and_then(|baseline| baseline.last_retained_sequence)
    }

    pub fn initial_state_emitted(&self, peer: ConnectionId) -> bool {
        self.peers
            .get(&peer)
            .is_some_and(|baseline| baseline.initialized)
    }

    pub(crate) fn peer_knows_entity(
        &self,
        peer: ConnectionId,
        entity: super::super::NetworkEntityId,
    ) -> bool {
        self.peers
            .get(&peer)
            .is_some_and(|baseline| baseline.known_entities.contains(&entity))
    }

    fn prepare_context(
        &mut self,
        catalog: &ScriptReplicationCatalog,
        ready_peers: &[ConnectionId],
        bridge: &ReplicationBridgeSession,
        registry_instance: u64,
    ) -> Result<Vec<ConnectionId>, EcsIrServerError> {
        let status = bridge.status();
        if !matches!(
            status.role,
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
        ) {
            return Err(EcsIrServerError::InvalidBridgeRole { role: status.role });
        }
        if status.generation == 0 {
            return Err(EcsIrServerError::ZeroBridgeGeneration);
        }
        if registry_instance == 0 {
            return Err(EcsIrServerError::RegistryInstanceSpaceExhausted);
        }

        let connected = bridge.peers().into_iter().collect::<HashSet<_>>();
        self.peers.retain(|peer, _| connected.contains(peer));
        self.recompute_retained_counts();
        if ready_peers.len() > MAX_REPLICATION_BRIDGE_PEERS {
            return Err(EcsIrServerError::ReadyPeerLimit {
                actual: ready_peers.len(),
            });
        }
        let mut ready = ready_peers.to_vec();
        ready.sort_unstable_by_key(|peer| peer.0);
        for pair in ready.windows(2) {
            if pair[0] == pair[1] {
                return Err(EcsIrServerError::DuplicateReadyPeer { peer: pair[0] });
            }
        }
        ready.retain(|peer| connected.contains(peer));

        let revision = catalog.registration_revision();
        let digest = catalog.schema().digest().get();
        if self.bridge_generation != Some(status.generation)
            || self.registration_revision != Some(revision)
            || self.schema_digest != Some(digest)
        {
            self.clear_peer_baselines();
            self.ready_peer_cursor = None;
            self.reference_identities.clear();
            self.membership.clear();
            self.bridge_generation = Some(status.generation);
            self.registration_revision = Some(revision);
            self.schema_digest = Some(digest);
            self.registry_instance = Some(registry_instance);
        } else if let Some(previous) = self.registry_instance {
            if previous != registry_instance {
                if !self.peers.is_empty() || !ready.is_empty() {
                    return Err(EcsIrServerError::RegistryInstanceChanged {
                        previous,
                        current: registry_instance,
                    });
                }
                self.reference_identities.clear();
                self.membership.clear();
                self.registry_instance = Some(registry_instance);
            }
        } else {
            self.registry_instance = Some(registry_instance);
        }

        self.peers
            .retain(|peer, _| ready.binary_search_by_key(&peer.0, |ready| ready.0).is_ok());
        self.recompute_retained_counts();
        Ok(ready)
    }
}
