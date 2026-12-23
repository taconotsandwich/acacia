use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_core::Resource;
use acacia_ecs::{ChangeReader, World};
use acacia_scripting_core::ScriptMutationBatch;

use crate::core::net::ConnectionId;

use super::super::bridge::{MAX_REPLICATION_BRIDGE_PEERS, ReplicationBridgeSession};
use super::super::entity::{MAX_ACTIVE_NETWORK_ENTITIES, NetworkEntityRegistry};
use super::super::script::ScriptReplicationCatalog;
use super::baseline::PeerBaseline;
#[cfg(feature = "native-script-replication")]
use super::current::collect_native_dirty_scripts;
use super::current::{CurrentScripts, collect_dirty_scripts};
use super::emission::emit_peer;
use super::errors::ServerReplicationError;
use super::kept::KeptScripts;
use super::membership::{ServerEmitWork, desired_peer_membership, next_membership, peer_interest_source};
use super::references::ServerReferenceIdentities;
use super::report::{
    PeerEmission, PeerEmissionErrorDisposition, ServerEmission, ServerPeerFailure, global_bridge_backpressure,
    peer_emission_error_disposition, projected_replacement_count, rotate_ready_peers,
};
use super::snapshots::ScriptSnapshots;
use super::{
    MAX_REPLICATION_SERVER_RETAINED_ENTITIES, MAX_REPLICATION_SERVER_RETAINED_SCRIPTS, MAX_REPLICATION_SERVER_SCRIPTS,
};
use crate::core::net::SessionRole;

#[derive(Default)]
pub struct ServerReplication {
    pub(super) bridge_generation: Option<u64>,
    pub(super) registration_revision: Option<u64>,
    pub(super) schema_digest: Option<u128>,
    pub(super) registry_instance: Option<u64>,
    pub(super) peers: HashMap<ConnectionId, PeerBaseline>,
    pub(super) retained_entities: usize,
    pub(super) retained_scripts: usize,
    pub(super) ready_peer_cursor: Option<ConnectionId>,
    pub(super) reference_identities: ServerReferenceIdentities,
    /// The scripts of the world as the last emit saw them. There are none after
    /// an emit that could not read them all, so the next one reads the world.
    pub(super) kept: Option<KeptScripts>,
    /// The number of the kept membership. It outlives the kept scripts, because
    /// the clients remember which membership they have.
    pub(super) membership: Option<NonZeroU64>,
    pub(super) snapshots: ScriptSnapshots,
    native_changes: ChangeReader,
    #[cfg(test)]
    pub(super) last_emit_work: ServerEmitWork,
}

impl Resource for ServerReplication {}

impl ServerReplication {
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
        self.retained_scripts = 0;
    }

    /// Starts again with the scripts of the world, for clients that have none.
    fn forget_scripts(&mut self) {
        self.kept = None;
        self.membership = None;
    }

    fn recompute_retained_counts(&mut self) {
        self.retained_entities = self.peers.values().map(|baseline| baseline.known_entities.len()).sum();
        self.retained_scripts = self.peers.values().map(|baseline| baseline.scripts.len()).sum();
    }

    pub(super) fn preflight_peer_baseline(
        &self,
        peer: ConnectionId,
        baseline: &PeerBaseline,
        target_entities: usize,
        target_scripts: usize,
    ) -> Result<(), ServerReplicationError> {
        if target_entities > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(ServerReplicationError::PeerEntityBaselineLimit);
        }
        if target_scripts > MAX_REPLICATION_SERVER_SCRIPTS {
            return Err(ServerReplicationError::PeerScriptBaselineLimit);
        }
        let projected_entities =
            projected_replacement_count(self.retained_entities, baseline.known_entities.len(), target_entities)?;
        if projected_entities > MAX_REPLICATION_SERVER_RETAINED_ENTITIES {
            return Err(ServerReplicationError::AggregatePeerEntityBaselineLimit {
                peer,
                projected: projected_entities,
                limit: MAX_REPLICATION_SERVER_RETAINED_ENTITIES,
            });
        }
        let projected_scripts =
            projected_replacement_count(self.retained_scripts, baseline.scripts.len(), target_scripts)?;
        if projected_scripts > MAX_REPLICATION_SERVER_RETAINED_SCRIPTS {
            return Err(ServerReplicationError::AggregatePeerScriptBaselineLimit {
                peer,
                projected: projected_scripts,
                limit: MAX_REPLICATION_SERVER_RETAINED_SCRIPTS,
            });
        }
        Ok(())
    }

    fn replace_retained_counts(&mut self, entities_before: usize, scripts_before: usize, baseline: &PeerBaseline) {
        self.retained_entities = self
            .retained_entities
            .checked_sub(entities_before)
            .and_then(|count| count.checked_add(baseline.known_entities.len()))
            .expect("server entity baseline accounting remains within its preflighted limit");
        self.retained_scripts = self
            .retained_scripts
            .checked_sub(scripts_before)
            .and_then(|count| count.checked_add(baseline.scripts.len()))
            .expect("server script baseline accounting remains within its preflighted limit");
    }

    pub fn emit(
        &mut self,
        world: &mut World,
        catalog: &ScriptReplicationCatalog,
        ready_peers: &[ConnectionId],
        bridge: &ReplicationBridgeSession,
        mutations: &ScriptMutationBatch,
    ) -> Result<ServerEmission, ServerReplicationError> {
        self.record_emit_work(ServerEmitWork::default());
        let mut work = ServerEmitWork::default();
        let registry_instance = world
            .get_resource::<NetworkEntityRegistry>()
            .ok_or(ServerReplicationError::MissingResource("NetworkEntityRegistry"))?
            .instance();
        let ready_peers = self.prepare_context(catalog, ready_peers, bridge, registry_instance)?;
        let mut kept = match self.take_kept(world, mutations) {
            Some(kept) => kept,
            None => KeptScripts::new(world, catalog)?,
        };
        let update = kept.update(world, catalog, &mut work)?;
        super::super::input_progress::synchronize_server(world, bridge);
        if update.membership {
            self.membership = Some(next_membership(self.membership)?);
            work.membership_changes += 1;
        }
        self.reference_identities.reconcile(world, &kept.current, &update);
        let emission = if ready_peers.is_empty() {
            self.record_emit_work(work);
            Ok(ServerEmission::reconciled_empty())
        } else {
            self.emit_to_peers(world, catalog, ready_peers, bridge, mutations, &kept.current, work)
        };
        if emission.as_ref().is_ok_and(ServerEmission::journal_covered) {
            kept.current.unsent_owners.clear();
            kept.current.unsent_scripts.clear();
        }
        self.kept = Some(kept);
        emission
    }

    /// The kept scripts, unless something came between that no change tells of.
    fn take_kept(&mut self, world: &World, mutations: &ScriptMutationBatch) -> Option<KeptScripts> {
        let registry = world.get_resource::<NetworkEntityRegistry>()?;
        self.kept
            .take()
            .filter(|kept| !mutations.full_resync_required && kept.follows(&registry))
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_to_peers(
        &mut self,
        world: &World,
        catalog: &ScriptReplicationCatalog,
        ready_peers: Vec<ConnectionId>,
        bridge: &ReplicationBridgeSession,
        mutations: &ScriptMutationBatch,
        current: &CurrentScripts,
        mut work: ServerEmitWork,
    ) -> Result<ServerEmission, ServerReplicationError> {
        let membership_revision = self.membership.expect("the first update numbers the membership");
        let registry = world.resource::<NetworkEntityRegistry>();
        let mut dirty = collect_dirty_scripts(mutations, catalog, &registry, current)?;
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
                    .acknowledging
                    .iter()
                    .filter(|key| current.scripts.contains_key(key))
                    .copied(),
            );
        }
        let native_read = world.change_read(&self.native_changes);
        #[cfg(feature = "native-script-replication")]
        let dirty = {
            let mut dirty = dirty;
            collect_native_dirty_scripts(world, native_read, &registry, current, &mut dirty);
            dirty
        };
        self.snapshots.begin_emit(current, membership_revision)?;
        let mut retained_chunks = 0usize;
        let mut retained_bytes = 0usize;
        let mut blocked_peers = Vec::new();
        let mut terminal_failures = Vec::new();
        let mut global_backpressure = None;

        let ordered_peers = rotate_ready_peers(&ready_peers, self.ready_peer_cursor);
        for peer in ordered_peers {
            let mut baseline = self.peers.remove(&peer).unwrap_or_default();
            let interest_source = peer_interest_source(world, peer);
            let peer_current = baseline.fully_emitted_membership_revision == Some(membership_revision)
                && baseline.fully_emitted_interest_source == Some(interest_source)
                && interest_source.is_stable();
            if peer_current
                && baseline.initialized
                && dirty.is_empty()
                && !mutations.full_resync_required
                && baseline.missing_owners(current).next().is_none()
                && baseline.missing_scripts(current).next().is_none()
            {
                work.fast_path_peers += 1;
                self.peers.insert(peer, baseline);
                self.ready_peer_cursor = Some(peer);
                continue;
            }

            let desired = (!peer_current).then(|| desired_peer_membership(world, peer, current, interest_source));
            let entities_before = baseline.known_entities.len();
            let scripts_before = baseline.scripts.len();
            let target_entities = desired
                .as_ref()
                .map_or(entities_before, |desired| desired.entities.len());
            let target_scripts = desired.as_ref().map_or(scripts_before, |desired| desired.scripts.len());
            if let Err(error) = self.preflight_peer_baseline(peer, &baseline, target_entities, target_scripts) {
                self.peers.insert(peer, baseline);
                match peer_emission_error_disposition(&error) {
                    PeerEmissionErrorDisposition::Resumable => blocked_peers.push(peer),
                    PeerEmissionErrorDisposition::Terminal => {
                        let removed = self.remove_peer(peer);
                        debug_assert!(removed, "terminal peer baseline was just reinserted");
                        terminal_failures.push(ServerPeerFailure { peer, error });
                    }
                    PeerEmissionErrorDisposition::Global => {
                        if let Some(source) = global_bridge_backpressure(&error) {
                            global_backpressure = Some(source);
                            break;
                        }
                        work.snapshot_materializations = self.snapshots.materializations;
                        self.record_emit_work(work);
                        return Err(error);
                    }
                }
                continue;
            }
            let retained_before = baseline.last_retained_sequence;
            let mut report = PeerEmission { chunks: 0, bytes: 0 };
            let result = emit_peer(
                peer,
                &mut baseline,
                world,
                catalog,
                current,
                peer_current,
                desired.as_ref(),
                membership_revision,
                interest_source,
                &dirty,
                mutations.full_resync_required,
                &mut self.snapshots,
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
                .ok_or(ServerReplicationError::CounterOverflow)?;
            retained_bytes = retained_bytes
                .checked_add(report.bytes)
                .ok_or(ServerReplicationError::CounterOverflow)?;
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
                            terminal_failures.push(ServerPeerFailure { peer, error });
                        }
                        PeerEmissionErrorDisposition::Global => {
                            if let Some(source) = global_bridge_backpressure(&error) {
                                global_backpressure = Some(source);
                                break;
                            }
                            work.snapshot_materializations = self.snapshots.materializations;
                            self.record_emit_work(work);
                            return Err(error);
                        }
                    }
                }
            }
        }

        work.snapshot_materializations = self.snapshots.materializations;
        self.record_emit_work(work);

        if blocked_peers.is_empty() && global_backpressure.is_none() {
            self.native_changes.commit(native_read);
        }

        Ok(ServerEmission {
            ready_peers,
            retained_chunks,
            retained_bytes,
            journal_covered: blocked_peers.is_empty() && global_backpressure.is_none(),
            blocked_peers,
            terminal_failures,
            global_backpressure,
        })
    }

    pub fn acknowledge(&mut self, peer: ConnectionId, sequence: NonZeroU64) -> Result<bool, ServerReplicationError> {
        let baseline = self
            .peers
            .get_mut(&peer)
            .ok_or(ServerReplicationError::UnknownPeer { peer })?;
        let retained = baseline
            .last_retained_sequence
            .ok_or(ServerReplicationError::AckBeforeSnapshot { peer })?;
        if sequence > retained {
            return Err(ServerReplicationError::AckBeyondRetained {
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
        self.retained_scripts -= baseline.scripts.len();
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
        self.forget_scripts();
        self.snapshots.clear();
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
        self.peers.get(&peer).is_some_and(|baseline| baseline.initialized)
    }

    pub(crate) fn peer_knows_entity(&self, peer: ConnectionId, entity: super::super::NetworkEntityId) -> bool {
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
    ) -> Result<Vec<ConnectionId>, ServerReplicationError> {
        let status = bridge.status();
        if !matches!(status.role, SessionRole::Server | SessionRole::Host) {
            return Err(ServerReplicationError::InvalidBridgeRole { role: status.role });
        }
        if status.generation == 0 {
            return Err(ServerReplicationError::ZeroBridgeGeneration);
        }
        if registry_instance == 0 {
            return Err(ServerReplicationError::RegistryInstanceSpaceExhausted);
        }

        let connected = bridge.peers().into_iter().collect::<HashSet<_>>();
        self.peers.retain(|peer, _| connected.contains(peer));
        self.recompute_retained_counts();
        if ready_peers.len() > MAX_REPLICATION_BRIDGE_PEERS {
            return Err(ServerReplicationError::ReadyPeerLimit {
                actual: ready_peers.len(),
            });
        }
        let mut ready = ready_peers.to_vec();
        ready.sort_unstable_by_key(|peer| peer.0);
        for pair in ready.windows(2) {
            if pair[0] == pair[1] {
                return Err(ServerReplicationError::DuplicateReadyPeer { peer: pair[0] });
            }
        }
        ready.retain(|peer| connected.contains(peer));

        let revision = catalog.registration_revision();
        let digest = catalog.schema().digest().value();
        if self.bridge_generation != Some(status.generation)
            || self.registration_revision != Some(revision)
            || self.schema_digest != Some(digest)
        {
            self.clear_peer_baselines();
            self.ready_peer_cursor = None;
            self.reference_identities.clear();
            self.forget_scripts();
            self.bridge_generation = Some(status.generation);
            self.registration_revision = Some(revision);
            self.schema_digest = Some(digest);
            self.registry_instance = Some(registry_instance);
        } else if let Some(previous) = self.registry_instance {
            if previous != registry_instance {
                if !self.peers.is_empty() || !ready.is_empty() {
                    return Err(ServerReplicationError::RegistryInstanceChanged {
                        previous,
                        current: registry_instance,
                    });
                }
                self.reference_identities.clear();
                self.forget_scripts();
                self.registry_instance = Some(registry_instance);
            }
        } else {
            self.registry_instance = Some(registry_instance);
        }

        self.peers
            .retain(|peer, _| ready.binary_search_by_key(&peer.0, |ready| ready.0).is_ok());
        self.recompute_retained_counts();
        if self.peers.is_empty() {
            self.snapshots.clear();
        }
        Ok(ready)
    }
}
