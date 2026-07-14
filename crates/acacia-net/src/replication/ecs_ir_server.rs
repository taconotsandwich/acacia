use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::script_packet::wire::{OwnerKey, OwnerKind};
use acacia_scripting_core::{
    DynamicFieldEncoding, DynamicScriptFields, ManagedScriptStore, ReferenceId, ReferenceOwnerId,
    ScriptMutationBatch, ScriptReferenceTable, ScriptTypeId, ScriptTypeMap,
};
use thiserror::Error;

use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;
#[cfg(feature = "interest")]
use crate::interest::InterestTracker;

use super::bridge::{
    ReplicationBridgeError, ReplicationBridgeRole, ReplicationBridgeSession,
    MAX_REPLICATION_BRIDGE_PEERS,
};
use super::ecs_ir_wire::{
    encode_ecs_ir_message, EcsIrMessage, EcsIrScriptKey, EcsIrSnapshotBatch, EcsIrWireError,
    MAX_SCRIPT_SNAPSHOTS_PER_BATCH,
};
use super::entity::{
    NetworkEntityError, NetworkEntityId, NetworkEntityRegistry, NetworkEntityRegistryDomain,
    MAX_ACTIVE_NETWORK_ENTITIES,
};
use super::script::{
    encode_script_snapshot, extract_script_snapshot, ScriptFieldRecord, ScriptFieldStorage,
    ScriptRecordSchema, ScriptReplicationCatalog, ScriptReplicationError,
};
use super::script_reference::{
    detach_script_reference_fields, NetworkReferenceId, ScriptReferenceCompositionError,
    MAX_NETWORK_REFERENCES_PER_ENTITY, MAX_NETWORK_REFERENCE_ID,
};
use super::wire::MAX_STRUCTURAL_ENTITIES_PER_MESSAGE;

pub const MAX_ECS_IR_SERVER_SCRIPTS: usize = 262_144;
pub const MAX_ECS_IR_SERVER_RETAINED_ENTITIES: usize = 1_048_576;
pub const MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS: usize = 4_194_304;
pub const MAX_ECS_IR_SERVER_REFERENCE_IDENTITIES: usize = 1_048_576;
const MAX_SERVER_SNAPSHOT_CACHE_BYTES: usize = MAX_APPLICATION_PAYLOAD_BYTES;
const MAX_SERVER_SNAPSHOT_CACHE_ENTRIES: usize = 4_096;
const SNAPSHOT_FINGERPRINT_DOMAIN: &[u8] = b"acacia.ecs-ir-script-snapshot\0v1";

#[derive(Clone, Copy, Default)]
struct ServerEmitWork {
    membership_rebuilds: usize,
    membership_entity_keys_compared: usize,
    membership_script_keys_compared: usize,
    fast_path_peers: usize,
    peer_membership_keys_walked: usize,
    peer_snapshot_candidates_walked: usize,
    snapshot_materializations: usize,
}

#[derive(Default)]
struct ServerMembershipCache {
    revision: Option<NonZeroU64>,
    entities: BTreeSet<NetworkEntityId>,
    snapshot_order: Vec<EcsIrScriptKey>,
    snapshot_ranks: BTreeMap<EcsIrScriptKey, usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InterestSourceRevision {
    AllEntities,
    #[cfg(feature = "interest")]
    Tracked {
        tracker_instance: u64,
        client_revision: u64,
    },
}

impl InterestSourceRevision {
    const fn is_stable(self) -> bool {
        match self {
            Self::AllEntities => true,
            #[cfg(feature = "interest")]
            Self::Tracked {
                tracker_instance,
                client_revision,
            } => tracker_instance != 0 && client_revision != 0,
        }
    }
}

#[derive(Default)]
pub struct EcsIrServerReplication {
    bridge_generation: Option<u64>,
    registration_revision: Option<u64>,
    schema_digest: Option<u128>,
    registry_instance: Option<u64>,
    peers: HashMap<ConnectionId, PeerBaseline>,
    retained_entities: usize,
    retained_script_fingerprints: usize,
    ready_peer_cursor: Option<ConnectionId>,
    reference_identities: ServerReferenceIdentities,
    membership: ServerMembershipCache,
    #[cfg(test)]
    last_emit_work: ServerEmitWork,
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

    fn preflight_peer_baseline(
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
        let membership_revision = self.membership.reconcile(&current, &mut work)?;
        self.reference_identities.reconcile(world, &current);
        if ready_peers.is_empty() {
            self.record_emit_work(work);
            return Ok(EcsIrServerEmission::reconciled_empty());
        }

        let dirty = collect_dirty_scripts(mutations, catalog, &current)?;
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
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    pub fn last_retained_sequence(&self, peer: ConnectionId) -> Option<NonZeroU64> {
        self.peers
            .get(&peer)
            .and_then(|baseline| baseline.last_retained_sequence)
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

#[derive(Debug, Eq, PartialEq)]
pub struct EcsIrServerPeerFailure {
    peer: ConnectionId,
    error: EcsIrServerError,
}

impl EcsIrServerPeerFailure {
    pub const fn peer(&self) -> ConnectionId {
        self.peer
    }

    pub const fn error(&self) -> &EcsIrServerError {
        &self.error
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct EcsIrServerEmission {
    ready_peers: Vec<ConnectionId>,
    retained_chunks: usize,
    retained_bytes: usize,
    journal_covered: bool,
    blocked_peers: Vec<ConnectionId>,
    terminal_failures: Vec<EcsIrServerPeerFailure>,
    global_backpressure: Option<ReplicationBridgeError>,
}

impl EcsIrServerEmission {
    fn empty() -> Self {
        Self {
            ready_peers: Vec::new(),
            retained_chunks: 0,
            retained_bytes: 0,
            journal_covered: false,
            blocked_peers: Vec::new(),
            terminal_failures: Vec::new(),
            global_backpressure: None,
        }
    }

    fn reconciled_empty() -> Self {
        Self {
            journal_covered: true,
            ..Self::empty()
        }
    }

    pub fn ready_peers(&self) -> &[ConnectionId] {
        &self.ready_peers
    }

    pub const fn retained_chunks(&self) -> usize {
        self.retained_chunks
    }

    pub const fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    pub const fn journal_covered(&self) -> bool {
        self.journal_covered
    }

    pub fn blocked_peers(&self) -> &[ConnectionId] {
        &self.blocked_peers
    }

    pub fn terminal_failures(&self) -> &[EcsIrServerPeerFailure] {
        &self.terminal_failures
    }

    pub const fn global_backpressure(&self) -> Option<&ReplicationBridgeError> {
        self.global_backpressure.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn backpressured_failure_for_test(
        ready_peers: Vec<ConnectionId>,
        peer: ConnectionId,
        error: EcsIrServerError,
        global_backpressure: ReplicationBridgeError,
    ) -> Self {
        Self {
            ready_peers,
            retained_chunks: 0,
            retained_bytes: 0,
            journal_covered: false,
            blocked_peers: Vec::new(),
            terminal_failures: vec![EcsIrServerPeerFailure { peer, error }],
            global_backpressure: Some(global_backpressure),
        }
    }
}

fn rotate_ready_peers(peers: &[ConnectionId], cursor: Option<ConnectionId>) -> Vec<ConnectionId> {
    let split = cursor.map_or(0, |cursor| peers.partition_point(|peer| peer.0 <= cursor.0));
    peers[split..]
        .iter()
        .chain(&peers[..split])
        .copied()
        .collect()
}

fn projected_replacement_count(
    total: usize,
    replaced: usize,
    replacement: usize,
) -> Result<usize, EcsIrServerError> {
    total
        .checked_sub(replaced)
        .and_then(|count| count.checked_add(replacement))
        .ok_or(EcsIrServerError::CounterOverflow)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum PeerEmissionErrorDisposition {
    Resumable,
    Terminal,
    Global,
}

fn peer_emission_error_disposition(error: &EcsIrServerError) -> PeerEmissionErrorDisposition {
    match error {
        EcsIrServerError::PeerBridge {
            source:
                ReplicationBridgeError::PeerQueueCapacity | ReplicationBridgeError::PeerByteCapacity,
            ..
        } => PeerEmissionErrorDisposition::Resumable,
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity,
            ..
        } => PeerEmissionErrorDisposition::Global,
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::UnknownPeer | ReplicationBridgeError::DisconnectPending,
            ..
        }
        | EcsIrServerError::PeerEntityBaselineLimit
        | EcsIrServerError::PeerScriptBaselineLimit
        | EcsIrServerError::AggregatePeerEntityBaselineLimit { .. }
        | EcsIrServerError::AggregatePeerScriptBaselineLimit { .. }
        | EcsIrServerError::SequenceExhausted => PeerEmissionErrorDisposition::Terminal,
        _ => PeerEmissionErrorDisposition::Global,
    }
}

fn global_bridge_backpressure(error: &EcsIrServerError) -> Option<ReplicationBridgeError> {
    match error {
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity,
            ..
        } => {
            let EcsIrServerError::PeerBridge { source, .. } = error else {
                unreachable!()
            };
            Some(source.clone())
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ScriptSnapshotFingerprint {
    digest: u128,
    encoded_len: u64,
}

impl ScriptSnapshotFingerprint {
    fn from_encoded(bytes: &[u8]) -> Self {
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(SNAPSHOT_FINGERPRINT_DOMAIN);
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
        Self {
            digest: hasher.digest128(),
            encoded_len: bytes.len() as u64,
        }
    }
}

#[derive(Default)]
struct ServerReferenceIdentities {
    entities: BTreeMap<NetworkEntityId, EntityReferenceIdentities>,
    total_assignments: usize,
}

impl ServerReferenceIdentities {
    fn clear(&mut self) {
        self.entities.clear();
        self.total_assignments = 0;
    }

    fn reconcile(&mut self, world: &World, current: &CurrentScripts) {
        self.retain_entities(&current.entities);
        for (network_entity, identities) in &mut self.entities {
            let local_entity = current
                .local_entities
                .get(network_entity)
                .expect("retained network entity has a local entity");
            if let Some(table) = world.get_component::<ScriptReferenceTable>(*local_entity) {
                let removed = identities.reconcile_table(table);
                self.total_assignments -= removed;
            } else {
                let removed = identities.clear_owner();
                self.total_assignments -= removed;
            }
        }
    }

    fn retain_entities(&mut self, present: &BTreeSet<NetworkEntityId>) {
        let mut removed = 0usize;
        self.entities.retain(|network_entity, identities| {
            let retained = present.contains(network_entity);
            if !retained {
                removed += identities.assignments.len();
            }
            retained
        });
        self.total_assignments -= removed;
    }

    fn network_id_for(
        &mut self,
        network_entity: NetworkEntityId,
        owner: ReferenceOwnerId,
        source_id: ReferenceId,
    ) -> Result<NetworkReferenceId, EcsIrServerError> {
        let identities = self.entities.entry(network_entity).or_default();
        let removed = identities.select_owner(owner);
        self.total_assignments -= removed;
        let key = (owner, source_id);
        if let Some(network_id) = identities.assignments.get(&key) {
            return Ok(*network_id);
        }
        if identities.assignments.len() >= MAX_NETWORK_REFERENCES_PER_ENTITY {
            return Err(EcsIrServerError::ReferenceIdentityCapacity {
                entity: network_entity,
                limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            });
        }
        if self.total_assignments >= MAX_ECS_IR_SERVER_REFERENCE_IDENTITIES {
            return Err(EcsIrServerError::AggregateReferenceIdentityLimit {
                limit: MAX_ECS_IR_SERVER_REFERENCE_IDENTITIES,
            });
        }
        let network_id = identities.allocate_network_id(network_entity)?;
        identities.assignments.insert(key, network_id);
        self.total_assignments += 1;
        Ok(network_id)
    }
}

struct EntityReferenceIdentities {
    active_owner: Option<ReferenceOwnerId>,
    next_network_id: Option<NonZeroU64>,
    assignments: BTreeMap<(ReferenceOwnerId, ReferenceId), NetworkReferenceId>,
}

impl Default for EntityReferenceIdentities {
    fn default() -> Self {
        Self {
            active_owner: None,
            next_network_id: Some(NonZeroU64::MIN),
            assignments: BTreeMap::new(),
        }
    }
}

impl EntityReferenceIdentities {
    fn allocate_network_id(
        &mut self,
        network_entity: NetworkEntityId,
    ) -> Result<NetworkReferenceId, EcsIrServerError> {
        let raw = self
            .next_network_id
            .ok_or(EcsIrServerError::ReferenceIdentityExhausted {
                entity: network_entity,
            })?;
        let network_id = NetworkReferenceId::new(raw.get()).ok_or(
            EcsIrServerError::ReferenceIdentityExhausted {
                entity: network_entity,
            },
        )?;
        self.next_network_id = raw
            .get()
            .checked_add(1)
            .filter(|next| *next <= MAX_NETWORK_REFERENCE_ID)
            .and_then(NonZeroU64::new);
        Ok(network_id)
    }

    fn reconcile_table(&mut self, table: &ScriptReferenceTable) -> usize {
        let owner = table.owner();
        let mut removed = self.select_owner(owner);
        let before = self.assignments.len();
        self.assignments.retain(|(entry_owner, source_id), _| {
            *entry_owner == owner && table.get(*source_id).is_some()
        });
        removed += before - self.assignments.len();
        removed
    }

    fn select_owner(&mut self, owner: ReferenceOwnerId) -> usize {
        if self.active_owner != Some(owner) {
            let removed = self.assignments.len();
            self.assignments.clear();
            self.active_owner = Some(owner);
            removed
        } else {
            0
        }
    }

    fn clear_owner(&mut self) -> usize {
        let removed = self.assignments.len();
        self.assignments.clear();
        self.active_owner = None;
        removed
    }
}

#[derive(Clone)]
struct MaterializedSnapshot {
    bytes: Vec<u8>,
    fingerprint: ScriptSnapshotFingerprint,
}

struct SnapshotMaterializationCache {
    entries: BTreeMap<EcsIrScriptKey, MaterializedSnapshot>,
    encoded_bytes: usize,
    materializations: usize,
}

impl SnapshotMaterializationCache {
    fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            encoded_bytes: 0,
            materializations: 0,
        }
    }

    fn get(&self, key: EcsIrScriptKey) -> Option<MaterializedSnapshot> {
        self.entries.get(&key).cloned()
    }

    fn retain(&mut self, key: EcsIrScriptKey, snapshot: &MaterializedSnapshot) {
        if self.entries.len() >= MAX_SERVER_SNAPSHOT_CACHE_ENTRIES {
            return;
        }
        let Some(next_bytes) = self.encoded_bytes.checked_add(snapshot.bytes.len()) else {
            return;
        };
        if next_bytes > MAX_SERVER_SNAPSHOT_CACHE_BYTES {
            return;
        }
        self.encoded_bytes = next_bytes;
        self.entries.insert(key, snapshot.clone());
    }
}

#[derive(Default)]
struct PeerBaseline {
    initialized: bool,
    fully_emitted_membership_revision: Option<NonZeroU64>,
    fully_emitted_interest_source: Option<InterestSourceRevision>,
    known_entities: BTreeSet<NetworkEntityId>,
    script_fingerprints: BTreeMap<EcsIrScriptKey, ScriptSnapshotFingerprint>,
    script_scan_cursor: Option<EcsIrScriptKey>,
    next_sequence: Option<NonZeroU64>,
    last_retained_sequence: Option<NonZeroU64>,
    last_acknowledged_sequence: Option<NonZeroU64>,
}

impl PeerBaseline {
    fn sequence(&mut self) -> Result<(NonZeroU64, Option<NonZeroU64>), EcsIrServerError> {
        let sequence = self.next_sequence.unwrap_or(NonZeroU64::MIN);
        let next = sequence.get().checked_add(1).and_then(NonZeroU64::new);
        if self.next_sequence.is_none() && self.last_retained_sequence.is_some() {
            return Err(EcsIrServerError::SequenceExhausted);
        }
        Ok((sequence, next))
    }

    fn preflight_retained(
        &self,
        batch: &EcsIrSnapshotBatch,
        script_keys: &[EcsIrScriptKey],
    ) -> Result<(), EcsIrServerError> {
        let removed_entities = batch
            .despawns()
            .iter()
            .filter(|entity| self.known_entities.contains(entity))
            .count();
        let mut added_entities = BTreeSet::new();
        for entity in batch.spawns() {
            if !self.known_entities.contains(entity) {
                added_entities.insert(*entity);
            }
        }
        for key in script_keys {
            if !self.known_entities.contains(&key.entity()) {
                added_entities.insert(key.entity());
            }
        }
        let projected_entities = self
            .known_entities
            .len()
            .checked_sub(removed_entities)
            .and_then(|count| count.checked_add(added_entities.len()))
            .ok_or(EcsIrServerError::CounterOverflow)?;
        if projected_entities > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(EcsIrServerError::PeerEntityBaselineLimit);
        }

        let despawned = batch.despawns().iter().copied().collect::<HashSet<_>>();
        let removed_scripts = self
            .script_fingerprints
            .keys()
            .filter(|key| {
                despawned.contains(&key.entity())
                    || batch.removed_scripts().binary_search(key).is_ok()
            })
            .count();
        let added_scripts = script_keys
            .iter()
            .filter(|key| !self.script_fingerprints.contains_key(key))
            .count();
        let projected_scripts = self
            .script_fingerprints
            .len()
            .checked_sub(removed_scripts)
            .and_then(|count| count.checked_add(added_scripts))
            .ok_or(EcsIrServerError::CounterOverflow)?;
        if projected_scripts > MAX_ECS_IR_SERVER_SCRIPTS {
            return Err(EcsIrServerError::PeerScriptBaselineLimit);
        }
        Ok(())
    }

    fn apply_retained(
        &mut self,
        batch: &EcsIrSnapshotBatch,
        script_fingerprints: &[(EcsIrScriptKey, ScriptSnapshotFingerprint)],
        scan_cursor_after: Option<EcsIrScriptKey>,
        next_sequence: Option<NonZeroU64>,
    ) {
        let despawned = batch.despawns().iter().copied().collect::<HashSet<_>>();
        for entity in batch.despawns() {
            self.known_entities.remove(entity);
        }
        self.script_fingerprints
            .retain(|key, _| !despawned.contains(&key.entity()));
        for removal in batch.removed_scripts() {
            self.script_fingerprints.remove(removal);
        }
        for entity in batch.spawns() {
            self.known_entities.insert(*entity);
        }
        for (key, fingerprint) in script_fingerprints {
            self.known_entities.insert(key.entity());
            self.script_fingerprints.insert(*key, *fingerprint);
        }
        if let Some(cursor) = scan_cursor_after {
            self.script_scan_cursor = Some(cursor);
        }
        self.last_retained_sequence = Some(batch.sequence());
        self.next_sequence = next_sequence;
    }
}

#[derive(Clone, Copy)]
struct RuntimeScriptStorage {
    entity: Entity,
    attachment_identity: u64,
}

struct CurrentScripts {
    scripts: BTreeMap<EcsIrScriptKey, RuntimeScriptStorage>,
    dependencies: BTreeMap<u64, Vec<u64>>,
    local_keys: HashMap<(Entity, u64), EcsIrScriptKey>,
    entity_scripts: HashMap<Entity, Vec<EcsIrScriptKey>>,
    #[cfg(feature = "interest")]
    network_entities: HashMap<Entity, NetworkEntityId>,
    local_entities: BTreeMap<NetworkEntityId, Entity>,
    entities: BTreeSet<NetworkEntityId>,
}

struct DesiredPeerMembership {
    entities: BTreeSet<NetworkEntityId>,
    scripts: BTreeSet<EcsIrScriptKey>,
}

fn peer_interest_source(world: &World, peer: ConnectionId) -> InterestSourceRevision {
    #[cfg(feature = "interest")]
    {
        world
            .get_resource::<InterestTracker>()
            .filter(|tracker| tracker.has_client(peer))
            .map_or(InterestSourceRevision::AllEntities, |tracker| {
                let (tracker_instance, client_revision) = tracker
                    .client_source_token(peer)
                    .expect("registered interest client has a source token");
                InterestSourceRevision::Tracked {
                    tracker_instance,
                    client_revision,
                }
            })
    }
    #[cfg(not(feature = "interest"))]
    {
        let _ = (world, peer);
        InterestSourceRevision::AllEntities
    }
}

fn desired_peer_membership(
    world: &World,
    peer: ConnectionId,
    current: &CurrentScripts,
    interest: InterestSourceRevision,
) -> DesiredPeerMembership {
    #[cfg(not(feature = "interest"))]
    let _ = (world, peer);
    match interest {
        InterestSourceRevision::AllEntities => DesiredPeerMembership {
            entities: current.entities.clone(),
            scripts: current.scripts.keys().copied().collect(),
        },
        #[cfg(feature = "interest")]
        InterestSourceRevision::Tracked { .. } => {
            let tracker = world
                .get_resource::<InterestTracker>()
                .expect("tracked interest source requires an interest tracker");
            let mut entities = BTreeSet::new();
            let mut scripts = BTreeSet::new();
            for local_entity in tracker.client_set(peer) {
                let Some(network_entity) = current.network_entities.get(&local_entity).copied()
                else {
                    continue;
                };
                entities.insert(network_entity);
                if let Some(keys) = current.entity_scripts.get(&local_entity) {
                    scripts.extend(keys.iter().copied());
                }
            }
            DesiredPeerMembership { entities, scripts }
        }
    }
}

impl ServerMembershipCache {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn reconcile(
        &mut self,
        current: &CurrentScripts,
        work: &mut ServerEmitWork,
    ) -> Result<NonZeroU64, EcsIrServerError> {
        if let Some(revision) = self.revision {
            work.membership_entity_keys_compared = current.entities.len();
            let entities_match = self.entities == current.entities;
            let scripts_match = self.snapshot_order.len() == current.scripts.len()
                && self.snapshot_ranks.len() == current.scripts.len()
                && current.scripts.keys().zip(self.snapshot_ranks.keys()).all(
                    |(current, cached)| {
                        work.membership_script_keys_compared += 1;
                        current == cached
                    },
                );
            if entities_match && scripts_match {
                return Ok(revision);
            }
        }

        let revision = self.revision.map_or(Ok(NonZeroU64::MIN), |revision| {
            revision
                .get()
                .checked_add(1)
                .and_then(NonZeroU64::new)
                .ok_or(EcsIrServerError::MembershipRevisionExhausted)
        })?;
        validate_current_script_dependencies(&current.scripts, &current.dependencies)?;
        let snapshot_order = order_script_keys(
            current.scripts.keys().copied().collect(),
            &current.dependencies,
            ScriptDependencyDirection::PrerequisitesFirst,
        )?;
        let snapshot_ranks = snapshot_order
            .iter()
            .copied()
            .enumerate()
            .map(|(rank, key)| (key, rank))
            .collect();

        self.revision = Some(revision);
        self.entities.clone_from(&current.entities);
        self.snapshot_order = snapshot_order;
        self.snapshot_ranks = snapshot_ranks;
        work.membership_rebuilds += 1;
        Ok(revision)
    }

    fn rank(&self, key: EcsIrScriptKey) -> usize {
        *self
            .snapshot_ranks
            .get(&key)
            .expect("current script membership has a cached dependency rank")
    }
}

#[derive(Clone, Copy)]
enum ScriptDependencyDirection {
    PrerequisitesFirst,
    DependentsFirst,
}

fn validate_current_script_dependencies(
    scripts: &BTreeMap<EcsIrScriptKey, RuntimeScriptStorage>,
    dependencies: &BTreeMap<u64, Vec<u64>>,
) -> Result<(), EcsIrServerError> {
    for key in scripts.keys() {
        for required_type_id in dependencies
            .get(&key.script_type_id())
            .into_iter()
            .flatten()
        {
            let required = EcsIrScriptKey::new(key.entity(), *required_type_id)?;
            if !scripts.contains_key(&required) {
                return Err(EcsIrServerError::MissingRequiredScript {
                    entity: key.entity(),
                    script_type_id: key.script_type_id(),
                    required_type_id: *required_type_id,
                });
            }
        }
    }
    Ok(())
}

fn order_script_keys(
    keys: BTreeSet<EcsIrScriptKey>,
    dependencies: &BTreeMap<u64, Vec<u64>>,
    direction: ScriptDependencyDirection,
) -> Result<Vec<EcsIrScriptKey>, EcsIrServerError> {
    let mut indegrees = keys
        .iter()
        .copied()
        .map(|key| (key, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut outgoing = BTreeMap::<EcsIrScriptKey, Vec<EcsIrScriptKey>>::new();
    for key in &keys {
        for required_type_id in dependencies
            .get(&key.script_type_id())
            .into_iter()
            .flatten()
        {
            let required = EcsIrScriptKey::new(key.entity(), *required_type_id)?;
            if !keys.contains(&required) {
                continue;
            }
            let (before, after) = match direction {
                ScriptDependencyDirection::PrerequisitesFirst => (required, *key),
                ScriptDependencyDirection::DependentsFirst => (*key, required),
            };
            *indegrees
                .get_mut(&after)
                .expect("dependency endpoint came from the candidate set") += 1;
            outgoing.entry(before).or_default().push(after);
        }
    }

    let mut ready = indegrees
        .iter()
        .filter_map(|(key, indegree)| (*indegree == 0).then_some(*key))
        .collect::<BTreeSet<_>>();
    let mut ordered = Vec::with_capacity(keys.len());
    while let Some(key) = ready.pop_first() {
        ordered.push(key);
        if let Some(next_keys) = outgoing.get(&key) {
            for next in next_keys {
                let indegree = indegrees
                    .get_mut(next)
                    .expect("dependency endpoint came from the candidate set");
                *indegree -= 1;
                if *indegree == 0 {
                    ready.insert(*next);
                }
            }
        }
    }
    if ordered.len() != keys.len() {
        return Err(EcsIrServerError::ScriptDependencyCycle);
    }
    Ok(ordered)
}

fn order_peer_snapshot_candidates(
    membership: &ServerMembershipCache,
    candidates: &BTreeSet<EcsIrScriptKey>,
    baseline: &PeerBaseline,
) -> Vec<EcsIrScriptKey> {
    let mut unknown = Vec::new();
    let mut known = Vec::new();
    for key in candidates {
        let ranked = (membership.rank(*key), *key);
        if baseline.script_fingerprints.contains_key(key) {
            known.push(ranked);
        } else {
            unknown.push(ranked);
        }
    }
    unknown.sort_unstable_by_key(|(rank, _)| *rank);
    known.sort_unstable_by_key(|(rank, _)| *rank);

    if let Some(cursor_rank) = baseline
        .script_scan_cursor
        .and_then(|cursor| membership.snapshot_ranks.get(&cursor).copied())
    {
        let split = known.partition_point(|(rank, _)| *rank <= cursor_rank);
        known.rotate_left(split);
    }
    unknown
        .into_iter()
        .chain(known)
        .map(|(_, key)| key)
        .collect()
}

fn validate_live_required_script_storage(
    runtime_types: &ScriptTypeMap,
    scripts: &ManagedScriptStore,
    attached: &[(Entity, u64, u64)],
) -> Result<(), EcsIrServerError> {
    let mut checked = HashSet::<(Entity, u64)>::new();
    let mut pending = Vec::new();
    for (entity, script_type_id, _) in attached {
        pending.push((*entity, *script_type_id, *script_type_id));
    }

    while let Some((entity, root_script_type_id, script_type_id)) = pending.pop() {
        if !checked.insert((entity, script_type_id)) {
            continue;
        }
        let info = runtime_types
            .active_info(ScriptTypeId(script_type_id))
            .ok_or(EcsIrServerError::MissingRuntimeScript { script_type_id })?;
        for required in &info.required_components {
            runtime_types
                .active_info(*required)
                .ok_or(EcsIrServerError::MissingRuntimeScript {
                    script_type_id: required.0,
                })?;
            if !scripts.contains(entity, *required) {
                return Err(EcsIrServerError::MissingLiveRequiredScript {
                    entity,
                    script_type_id: root_script_type_id,
                    required_type_id: required.0,
                });
            }
            pending.push((entity, root_script_type_id, required.0));
        }
    }
    Ok(())
}

fn collect_current_scripts(
    world: &mut World,
    catalog: &ScriptReplicationCatalog,
) -> Result<CurrentScripts, EcsIrServerError> {
    let mut attached = {
        let runtime_types = world
            .get_resource::<ScriptTypeMap>()
            .ok_or(EcsIrServerError::MissingResource("ScriptTypeMap"))?;
        if runtime_types.active_revision() != catalog.registration_revision() {
            return Err(EcsIrServerError::CatalogRevisionMismatch {
                catalog: catalog.registration_revision(),
                runtime: runtime_types.active_revision(),
            });
        }

        for schema in catalog.records() {
            let type_id = ScriptTypeId(schema.script_type_id().get());
            let runtime = runtime_types.active_info(type_id).ok_or(
                EcsIrServerError::MissingRuntimeScript {
                    script_type_id: type_id.0,
                },
            )?;
            if runtime.field_blob_size != schema.fixed_blob_size() {
                return Err(EcsIrServerError::RuntimeBlobSizeMismatch {
                    script_type_id: type_id.0,
                    expected: schema.fixed_blob_size(),
                    actual: runtime.field_blob_size,
                });
            }
        }
        let scripts = world
            .get_resource::<ManagedScriptStore>()
            .ok_or(EcsIrServerError::MissingResource("ManagedScriptStore"))?;
        let mut attached = Vec::new();
        for (entity, script_type_id, entry) in scripts.iter() {
            let Some(schema) = catalog.record(script_type_id.0) else {
                continue;
            };
            if entry.fixed_fields().len() != schema.fixed_blob_size() {
                return Err(EcsIrServerError::RuntimeBlobSizeMismatch {
                    script_type_id: script_type_id.0,
                    expected: schema.fixed_blob_size(),
                    actual: entry.fixed_fields().len(),
                });
            }
            attached.push((entity, script_type_id.0, entry.attachment_identity()));
        }
        if attached.len() > MAX_ECS_IR_SERVER_SCRIPTS {
            return Err(EcsIrServerError::CurrentScriptLimit {
                actual: attached.len(),
            });
        }
        validate_live_required_script_storage(runtime_types, scripts, &attached)?;
        attached
    };

    let dependencies = catalog
        .records()
        .map(|schema| {
            let script_type_id = schema.script_type_id().get();
            (
                script_type_id,
                catalog.replicated_requirements(script_type_id).to_vec(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    attached.sort_unstable_by_key(|(entity, script_type_id, _)| {
        (entity.index(), entity.generation(), *script_type_id)
    });

    let mut replicated_entities = attached
        .iter()
        .map(|(entity, _, _)| *entity)
        .collect::<Vec<_>>();
    replicated_entities.dedup();
    world
        .get_resource_mut::<NetworkEntityRegistry>()
        .ok_or(EcsIrServerError::MissingResource("NetworkEntityRegistry"))?
        .reconcile_domain(
            NetworkEntityRegistryDomain::EcsIr,
            replicated_entities.iter().copied(),
        )?;

    let registry = world
        .get_resource::<NetworkEntityRegistry>()
        .expect("network entity registry was checked above");
    let mut scripts = BTreeMap::new();
    let mut local_keys = HashMap::new();
    let mut entity_scripts = HashMap::<Entity, Vec<EcsIrScriptKey>>::new();
    #[cfg(feature = "interest")]
    let mut network_entities = HashMap::new();
    let mut local_entities = BTreeMap::new();
    let mut entities = BTreeSet::new();
    for (entity, script_type_id, attachment_identity) in attached {
        let network_entity = registry
            .id_for(entity)
            .ok_or(EcsIrServerError::MissingNetworkIdentity { entity })?;
        let key = EcsIrScriptKey::new(network_entity, script_type_id)?;
        if scripts
            .insert(
                key,
                RuntimeScriptStorage {
                    entity,
                    attachment_identity,
                },
            )
            .is_some()
        {
            return Err(EcsIrServerError::DuplicateAttachedScript {
                entity,
                script_type_id,
            });
        }
        local_keys.insert((entity, script_type_id), key);
        entity_scripts.entry(entity).or_default().push(key);
        #[cfg(feature = "interest")]
        network_entities.insert(entity, network_entity);
        local_entities.insert(network_entity, entity);
        entities.insert(network_entity);
    }
    for keys in entity_scripts.values_mut() {
        keys.sort_unstable();
    }
    Ok(CurrentScripts {
        scripts,
        dependencies,
        local_keys,
        entity_scripts,
        #[cfg(feature = "interest")]
        network_entities,
        local_entities,
        entities,
    })
}

fn collect_dirty_scripts(
    mutations: &ScriptMutationBatch,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
) -> Result<BTreeSet<EcsIrScriptKey>, EcsIrServerError> {
    if mutations.full_resync_required {
        return Ok(current.scripts.keys().copied().collect());
    }
    let mut dirty = BTreeSet::new();
    for owner in &mutations.owner_resyncs {
        collect_dirty_owner(owner, catalog, current, &mut dirty)?;
    }
    for mutation in &mutations.fields {
        if mutation.field_id == 0 {
            return Err(EcsIrServerError::ZeroMutationFieldId);
        }
        collect_dirty_owner(&mutation.owner, catalog, current, &mut dirty)?;
    }
    Ok(dirty)
}

fn collect_dirty_owner(
    owner: &OwnerKey,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    dirty: &mut BTreeSet<EcsIrScriptKey>,
) -> Result<(), EcsIrServerError> {
    let entity = entity_from_owner(owner)?;
    match owner.owner_kind {
        OwnerKind::Script => {
            if let Some(key) = current.local_keys.get(&(entity, owner.concrete_type_id)) {
                let runtime = current
                    .scripts
                    .get(key)
                    .expect("local script key references current runtime storage");
                if runtime.attachment_identity != owner.table_owner_id {
                    return Ok(());
                }
                let schema = catalog.record(owner.concrete_type_id).ok_or(
                    EcsIrServerError::MissingCatalogScript {
                        script_type_id: owner.concrete_type_id,
                    },
                )?;
                if owner.layout_id != schema.layout_id().get() {
                    return Err(EcsIrServerError::MutationLayoutMismatch {
                        script_type_id: owner.concrete_type_id,
                        expected: schema.layout_id().get(),
                        actual: owner.layout_id,
                    });
                }
                dirty.insert(*key);
            }
        }
        OwnerKind::Reference => {
            if let Some(keys) = current.entity_scripts.get(&entity) {
                dirty.extend(keys.iter().copied());
            }
        }
    }
    Ok(())
}

fn entity_from_owner(owner: &OwnerKey) -> Result<Entity, EcsIrServerError> {
    let entity = Entity::new(owner.entity_bits as u32, (owner.entity_bits >> 32) as u32);
    if entity.generation() == 0 {
        return Err(EcsIrServerError::InvalidMutationEntity {
            entity_bits: owner.entity_bits,
        });
    }
    Ok(entity)
}

struct PeerEmission {
    chunks: usize,
    bytes: usize,
}

#[allow(clippy::too_many_arguments)]
fn emit_peer(
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    membership: &ServerMembershipCache,
    peer_current: bool,
    desired: Option<&DesiredPeerMembership>,
    membership_revision: NonZeroU64,
    interest_source: InterestSourceRevision,
    dirty: &BTreeSet<EcsIrScriptKey>,
    full_resync: bool,
    snapshot_cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
    bridge: &ReplicationBridgeSession,
    work: &mut ServerEmitWork,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    let (spawns, despawns, removals) = if peer_current {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let desired = desired.expect("stale peer has desired membership");
        work.peer_membership_keys_walked += desired.entities.len()
            + baseline.known_entities.len()
            + desired.scripts.len()
            + baseline.script_fingerprints.len();
        let spawns = desired
            .entities
            .difference(&baseline.known_entities)
            .copied()
            .collect::<Vec<_>>();
        let despawns = baseline
            .known_entities
            .difference(&desired.entities)
            .copied()
            .collect::<Vec<_>>();
        let structural = spawns
            .iter()
            .chain(&despawns)
            .copied()
            .collect::<HashSet<_>>();
        let removals = baseline
            .script_fingerprints
            .keys()
            .filter(|key| !desired.scripts.contains(key) && !structural.contains(&key.entity()))
            .copied()
            .collect::<BTreeSet<_>>();
        let removals = order_script_keys(
            removals,
            &current.dependencies,
            ScriptDependencyDirection::DependentsFirst,
        )?;
        (spawns, despawns, removals)
    };

    let force_all = !baseline.initialized || full_resync;
    let mut snapshots = if force_all {
        if peer_current {
            baseline.script_fingerprints.keys().copied().collect()
        } else {
            desired
                .expect("stale peer has desired membership")
                .scripts
                .clone()
        }
    } else if peer_current {
        BTreeSet::new()
    } else {
        desired
            .expect("stale peer has desired membership")
            .scripts
            .iter()
            .filter(|key| !baseline.script_fingerprints.contains_key(key))
            .copied()
            .collect()
    };
    snapshots.extend(
        dirty
            .iter()
            .filter(|key| {
                if peer_current {
                    baseline.known_entities.contains(&key.entity())
                } else {
                    desired
                        .expect("stale peer has desired membership")
                        .scripts
                        .contains(key)
                }
            })
            .copied(),
    );

    let mut pending = PendingChunk::new();
    for entity in despawns {
        push_change(
            Change::Despawn(entity),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
        )?;
    }
    for key in removals {
        push_change(
            Change::Remove(key),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
        )?;
    }
    for entity in spawns {
        push_change(
            Change::Spawn(entity),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
        )?;
    }

    work.peer_snapshot_candidates_walked += snapshots.len();
    let ordered_snapshots = order_peer_snapshot_candidates(membership, &snapshots, baseline);
    emit_script_range(
        ordered_snapshots.into_iter(),
        peer,
        baseline,
        world,
        catalog,
        current,
        snapshot_cache,
        reference_identities,
        &mut pending,
        bridge,
        report,
    )?;
    flush_chunk(peer, baseline, &mut pending, bridge, report)?;
    baseline.initialized = true;
    baseline.fully_emitted_membership_revision = Some(membership_revision);
    baseline.fully_emitted_interest_source = Some(interest_source);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_script_range(
    keys: impl Iterator<Item = EcsIrScriptKey>,
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    snapshot_cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    for key in keys {
        let snapshot = materialize_cached_snapshot(
            world,
            catalog,
            key,
            *current
                .scripts
                .get(&key)
                .expect("snapshot key came from current scripts"),
            snapshot_cache,
            reference_identities,
        )?;
        if baseline.script_fingerprints.get(&key) == Some(&snapshot.fingerprint) {
            advance_scan_cursor(baseline, pending, key);
            continue;
        }
        push_change(
            Change::Script(key, snapshot.fingerprint, snapshot.bytes),
            peer,
            baseline,
            pending,
            bridge,
            report,
        )?;
        pending.scan_cursor_after = Some(key);
    }
    Ok(())
}

fn advance_scan_cursor(
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    cursor: EcsIrScriptKey,
) {
    if pending.is_empty() {
        baseline.script_scan_cursor = Some(cursor);
    } else {
        pending.scan_cursor_after = Some(cursor);
    }
}

fn materialize_cached_snapshot(
    world: &World,
    catalog: &ScriptReplicationCatalog,
    key: EcsIrScriptKey,
    runtime: RuntimeScriptStorage,
    cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
) -> Result<MaterializedSnapshot, EcsIrServerError> {
    if let Some(snapshot) = cache.get(key) {
        return Ok(snapshot);
    }
    cache.materializations = cache
        .materializations
        .checked_add(1)
        .ok_or(EcsIrServerError::CounterOverflow)?;
    let bytes = materialize_script_snapshot(world, catalog, key, runtime, reference_identities)?;
    let snapshot = MaterializedSnapshot {
        fingerprint: ScriptSnapshotFingerprint::from_encoded(&bytes),
        bytes,
    };
    cache.retain(key, &snapshot);
    Ok(snapshot)
}

enum Change {
    Spawn(NetworkEntityId),
    Despawn(NetworkEntityId),
    Remove(EcsIrScriptKey),
    Script(EcsIrScriptKey, ScriptSnapshotFingerprint, Vec<u8>),
}

fn push_change(
    change: Change,
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    if !pending.can_push(&change) {
        flush_chunk(peer, baseline, pending, bridge, report)?;
    }
    if !pending.can_push(&change) {
        return Err(EcsIrServerError::ChangeExceedsChunkLimit);
    }
    pending.push(change);
    Ok(())
}

fn flush_chunk(
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    if pending.is_empty() {
        return Ok(());
    }
    let (sequence, next_sequence) = baseline.sequence()?;
    let PendingChunk {
        spawns,
        despawns,
        mut removals,
        script_fingerprints,
        scripts,
        scan_cursor_after,
        encoded_bytes: _,
    } = std::mem::replace(pending, PendingChunk::new());
    removals.sort_unstable();
    let mut script_entries = script_fingerprints
        .into_iter()
        .zip(scripts)
        .map(|((key, fingerprint), bytes)| (key, fingerprint, bytes))
        .collect::<Vec<_>>();
    script_entries.sort_unstable_by_key(|(key, _, _)| *key);
    let mut script_fingerprints = Vec::with_capacity(script_entries.len());
    let mut scripts = Vec::with_capacity(script_entries.len());
    for (key, fingerprint, bytes) in script_entries {
        script_fingerprints.push((key, fingerprint));
        scripts.push(bytes);
    }
    let script_keys = script_fingerprints
        .iter()
        .map(|(key, _)| *key)
        .collect::<Vec<_>>();
    let batch = EcsIrSnapshotBatch::new(sequence, spawns, despawns, removals, scripts)?;
    baseline.preflight_retained(&batch, &script_keys)?;
    let message = EcsIrMessage::Snapshot(batch);
    let payload = encode_ecs_ir_message(&message)?;
    let payload_len = payload.len();
    bridge
        .enqueue_outbound(peer, payload)
        .map_err(|source| EcsIrServerError::PeerBridge { peer, source })?;
    let EcsIrMessage::Snapshot(batch) = &message else {
        unreachable!("server emission constructed a snapshot message")
    };
    baseline.apply_retained(
        batch,
        &script_fingerprints,
        scan_cursor_after,
        next_sequence,
    );
    report.chunks = report
        .chunks
        .checked_add(1)
        .ok_or(EcsIrServerError::CounterOverflow)?;
    report.bytes = report
        .bytes
        .checked_add(payload_len)
        .ok_or(EcsIrServerError::CounterOverflow)?;
    Ok(())
}

struct PendingChunk {
    spawns: Vec<NetworkEntityId>,
    despawns: Vec<NetworkEntityId>,
    removals: Vec<EcsIrScriptKey>,
    script_fingerprints: Vec<(EcsIrScriptKey, ScriptSnapshotFingerprint)>,
    scripts: Vec<Vec<u8>>,
    scan_cursor_after: Option<EcsIrScriptKey>,
    encoded_bytes: usize,
}

impl PendingChunk {
    fn new() -> Self {
        Self {
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            script_fingerprints: Vec::new(),
            scripts: Vec::new(),
            scan_cursor_after: None,
            encoded_bytes: 32,
        }
    }

    fn is_empty(&self) -> bool {
        self.spawns.is_empty()
            && self.despawns.is_empty()
            && self.removals.is_empty()
            && self.scripts.is_empty()
    }

    fn can_push(&self, change: &Change) -> bool {
        let structural = self.spawns.len() + self.despawns.len();
        let scripts = self.removals.len() + self.scripts.len();
        let additional = match change {
            Change::Spawn(_) | Change::Despawn(_) => {
                if structural >= MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
                    return false;
                }
                8
            }
            Change::Remove(_) => {
                if scripts >= MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
                    return false;
                }
                16
            }
            Change::Script(_, _, bytes) => {
                if scripts >= MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
                    return false;
                }
                let Some(additional) = 4usize.checked_add(bytes.len()) else {
                    return false;
                };
                additional
            }
        };
        self.encoded_bytes
            .checked_add(additional)
            .is_some_and(|total| total <= MAX_APPLICATION_PAYLOAD_BYTES)
    }

    fn push(&mut self, change: Change) {
        match change {
            Change::Spawn(entity) => {
                self.spawns.push(entity);
                self.encoded_bytes += 8;
            }
            Change::Despawn(entity) => {
                self.despawns.push(entity);
                self.encoded_bytes += 8;
            }
            Change::Remove(key) => {
                self.removals.push(key);
                self.encoded_bytes += 16;
            }
            Change::Script(key, fingerprint, bytes) => {
                self.encoded_bytes += 4 + bytes.len();
                self.script_fingerprints.push((key, fingerprint));
                self.scripts.push(bytes);
            }
        }
    }
}

fn materialize_script_snapshot(
    world: &World,
    catalog: &ScriptReplicationCatalog,
    key: EcsIrScriptKey,
    runtime: RuntimeScriptStorage,
    reference_identities: &mut ServerReferenceIdentities,
) -> Result<Vec<u8>, EcsIrServerError> {
    let schema =
        catalog
            .record(key.script_type_id())
            .ok_or(EcsIrServerError::MissingCatalogScript {
                script_type_id: key.script_type_id(),
            })?;
    let scripts = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(EcsIrServerError::MissingResource("ManagedScriptStore"))?;
    let entry = scripts
        .get(runtime.entity, ScriptTypeId(key.script_type_id()))
        .ok_or(EcsIrServerError::MissingManagedScript {
            entity: runtime.entity,
            script_type_id: key.script_type_id(),
        })?;
    if entry.fixed_fields().len() != schema.fixed_blob_size() {
        return Err(EcsIrServerError::RuntimeBlobSizeMismatch {
            script_type_id: key.script_type_id(),
            expected: schema.fixed_blob_size(),
            actual: entry.fixed_fields().len(),
        });
    }
    let needs_fixed = schema
        .fields()
        .iter()
        .any(|field| field.storage() == ScriptFieldStorage::Fixed);
    let fixed_blob = needs_fixed.then_some(entry.fixed_fields());
    let dynamic_fields = scripts.dynamic_fields(runtime.entity);
    let reference_fields =
        collect_reference_field_records(schema, fixed_blob, dynamic_fields, key.script_type_id())?;
    let detached = if reference_fields.is_empty() {
        None
    } else {
        let reference_schema = world
            .get_resource::<FieldMapResource>()
            .ok_or(EcsIrServerError::MissingResource("FieldMapResource"))?
            .reference_schema();
        let empty_table;
        let table = match world.get_component::<ScriptReferenceTable>(runtime.entity) {
            Some(table) => table,
            None => {
                empty_table = ScriptReferenceTable::new(reference_schema.clone());
                &empty_table
            }
        };
        let mut identity_error = None;
        let result = detach_script_reference_fields(
            schema,
            &reference_fields,
            reference_schema.as_ref(),
            table,
            |source_id| match reference_identities.network_id_for(
                key.entity(),
                table.owner(),
                source_id,
            ) {
                Ok(network_id) => Some(network_id),
                Err(error) => {
                    identity_error = Some(error);
                    None
                }
            },
        );
        if let Some(error) = identity_error {
            return Err(error);
        }
        Some(result?)
    };
    let snapshot = extract_script_snapshot(
        catalog,
        key.entity(),
        key.script_type_id(),
        fixed_blob,
        dynamic_fields,
        detached,
    )?;
    Ok(encode_script_snapshot(&snapshot)?)
}

fn collect_reference_field_records(
    schema: &ScriptRecordSchema,
    fixed_blob: Option<&[u8]>,
    dynamic_fields: Option<&DynamicScriptFields>,
    script_type_id: u64,
) -> Result<Vec<ScriptFieldRecord>, EcsIrServerError> {
    let mut records = Vec::new();
    for field in schema
        .fields()
        .iter()
        .filter(|field| field.contains_reference_ordinals())
    {
        let bytes = match field.storage() {
            ScriptFieldStorage::Fixed => {
                let blob =
                    fixed_blob.ok_or(EcsIrServerError::MissingFixedStorage { script_type_id })?;
                let offset = field.fixed_offset().expect("fixed field offset");
                let size = field.fixed_size().expect("fixed field size");
                blob[offset..offset + size].to_vec()
            }
            ScriptFieldStorage::Dynamic => {
                let storage = dynamic_fields
                    .ok_or(EcsIrServerError::MissingDynamicStorage { script_type_id })?;
                let metadata = field.dynamic_entry().expect("dynamic field metadata");
                let value = storage.get(script_type_id, &metadata.name).ok_or_else(|| {
                    EcsIrServerError::MissingDynamicField {
                        script_type_id,
                        field_name: metadata.name.clone(),
                    }
                })?;
                if value.encoding != DynamicFieldEncoding::Binary {
                    return Err(EcsIrServerError::NonCanonicalDynamicEncoding {
                        script_type_id,
                        field_name: metadata.name.clone(),
                    });
                }
                value.bytes.clone()
            }
        };
        records.push(ScriptFieldRecord::try_new(
            field.field_id().get(),
            field.storage(),
            field.predict(),
            bytes,
        )?);
    }
    Ok(records)
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum EcsIrServerError {
    #[error("ECS IR server requires a server or host bridge role, got {role:?}")]
    InvalidBridgeRole { role: ReplicationBridgeRole },
    #[error("ECS IR server bridge generation must be nonzero")]
    ZeroBridgeGeneration,
    #[error("network entity registry instance space is exhausted")]
    RegistryInstanceSpaceExhausted,
    #[error("network entity registry changed from instance {previous} to {current} while ECS IR peers were active")]
    RegistryInstanceChanged { previous: u64, current: u64 },
    #[error("ECS IR ready peer count {actual} exceeds {MAX_REPLICATION_BRIDGE_PEERS}")]
    ReadyPeerLimit { actual: usize },
    #[error("ECS IR ready peer list contains duplicate {peer:?}")]
    DuplicateReadyPeer { peer: ConnectionId },
    #[error("ECS IR server does not know peer {peer:?}")]
    UnknownPeer { peer: ConnectionId },
    #[error("ECS IR peer {peer:?} acknowledged before a retained snapshot")]
    AckBeforeSnapshot { peer: ConnectionId },
    #[error("ECS IR peer {peer:?} acknowledged {received}, beyond retained sequence {retained}")]
    AckBeyondRetained {
        peer: ConnectionId,
        retained: NonZeroU64,
        received: NonZeroU64,
    },
    #[error("ECS IR server sequence space is exhausted")]
    SequenceExhausted,
    #[error("ECS IR server membership revision space is exhausted")]
    MembershipRevisionExhausted,
    #[error("ECS IR server counter overflow")]
    CounterOverflow,
    #[error("ECS IR server is missing world resource {0}")]
    MissingResource(&'static str),
    #[error("script catalog revision {catalog} differs from runtime revision {runtime}")]
    CatalogRevisionMismatch { catalog: u64, runtime: u64 },
    #[error("runtime script type {script_type_id:#018x} is missing")]
    MissingRuntimeScript { script_type_id: u64 },
    #[error("catalog script type {script_type_id:#018x} is missing")]
    MissingCatalogScript { script_type_id: u64 },
    #[error(
        "script type {script_type_id:#018x} runtime blob size mismatch: expected {expected}, got {actual}"
    )]
    RuntimeBlobSizeMismatch {
        script_type_id: u64,
        expected: usize,
        actual: usize,
    },
    #[error("current replicated script count {actual} exceeds {MAX_ECS_IR_SERVER_SCRIPTS}")]
    CurrentScriptLimit { actual: usize },
    #[error("peer entity baseline capacity exceeded")]
    PeerEntityBaselineLimit,
    #[error("peer script baseline capacity exceeded")]
    PeerScriptBaselineLimit,
    #[error(
        "peer {peer:?} raises aggregate entity baseline count to {projected}, exceeding {limit}"
    )]
    AggregatePeerEntityBaselineLimit {
        peer: ConnectionId,
        projected: usize,
        limit: usize,
    },
    #[error(
        "peer {peer:?} raises aggregate script baseline count to {projected}, exceeding {limit}"
    )]
    AggregatePeerScriptBaselineLimit {
        peer: ConnectionId,
        projected: usize,
        limit: usize,
    },
    #[error(
        "network entity {entity:?} script type {script_type_id:#018x} is missing required replicated script type {required_type_id:#018x}"
    )]
    MissingRequiredScript {
        entity: NetworkEntityId,
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error(
        "entity {entity:?} script type {script_type_id:#018x} is missing live required script storage for type {required_type_id:#018x}"
    )]
    MissingLiveRequiredScript {
        entity: Entity,
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error("replicated script dependency graph contains a cycle")]
    ScriptDependencyCycle,
    #[error("network entity {entity:?} reference identity count exceeds {limit}")]
    ReferenceIdentityCapacity {
        entity: NetworkEntityId,
        limit: usize,
    },
    #[error("aggregate server reference identity count exceeds {limit}")]
    AggregateReferenceIdentityLimit { limit: usize },
    #[error("network entity {entity:?} reference identity space is exhausted")]
    ReferenceIdentityExhausted { entity: NetworkEntityId },
    #[error("entity {entity:?} has no stable network identity")]
    MissingNetworkIdentity { entity: Entity },
    #[error("entity {entity:?} attaches script type {script_type_id:#018x} more than once")]
    DuplicateAttachedScript { entity: Entity, script_type_id: u64 },
    #[error("mutation owner uses invalid local entity bits {entity_bits:#018x}")]
    InvalidMutationEntity { entity_bits: u64 },
    #[error("script mutation field ID must be nonzero")]
    ZeroMutationFieldId,
    #[error(
        "script mutation type {script_type_id:#018x} layout mismatch: expected {expected:#018x}, got {actual:#018x}"
    )]
    MutationLayoutMismatch {
        script_type_id: u64,
        expected: u64,
        actual: u64,
    },
    #[error("one ECS IR change cannot fit a bounded transport chunk")]
    ChangeExceedsChunkLimit,
    #[error("entity {entity:?} has no managed script entry for type {script_type_id:#018x}")]
    MissingManagedScript { entity: Entity, script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no fixed-field storage")]
    MissingFixedStorage { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no dynamic storage")]
    MissingDynamicStorage { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} is missing dynamic field {field_name}")]
    MissingDynamicField {
        script_type_id: u64,
        field_name: String,
    },
    #[error(
        "script type {script_type_id:#018x} dynamic field {field_name} is not canonical binary"
    )]
    NonCanonicalDynamicEncoding {
        script_type_id: u64,
        field_name: String,
    },
    #[error("ECS IR peer {peer:?} bridge enqueue failed: {source}")]
    PeerBridge {
        peer: ConnectionId,
        source: ReplicationBridgeError,
    },
    #[error(transparent)]
    Entity(#[from] NetworkEntityError),
    #[error(transparent)]
    Script(#[from] ScriptReplicationError),
    #[error(transparent)]
    Reference(#[from] ScriptReferenceCompositionError),
    #[error(transparent)]
    Wire(#[from] EcsIrWireError),
}

#[cfg(test)]
mod tests {
    use acacia_scripting_core::field_map::{
        canonical_network_schema_id, canonical_script_layout_fingerprint, FieldBlobEntry,
        FieldEntry, ReplicationPolicy, DYNAMIC_TAG_I32,
    };
    use acacia_scripting_core::{
        CallbackMask, GCHandle, ManagedScriptEntry, ScriptFieldMutation, ScriptMutationBatch,
        ScriptSlot,
    };
    #[cfg(feature = "interest")]
    use glam::Vec3;

    use super::*;
    #[cfg(feature = "interest")]
    use crate::interest::{InterestConfig, InterestTracker};
    use crate::replication::bridge::{
        MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
    };
    use crate::replication::ecs_ir_wire::decode_ecs_ir_message;
    use crate::replication::script::{decode_script_snapshot, discover_script_replication_catalog};

    const SCRIPT_TYPE_ID: u64 = 0x5a17_0000_0000_0001;

    struct Fixture {
        world: World,
        catalog: ScriptReplicationCatalog,
        entity: Entity,
        entities: Vec<Entity>,
        layout_id: u64,
    }

    fn field_entry() -> FieldBlobEntry {
        let mut entry = FieldBlobEntry {
            type_id: SCRIPT_TYPE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: Vec::new(),
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::replicated(false),
                ecs_offset: 0,
                name: "Health".to_owned(),
                aliases: Vec::new(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        };
        entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
        entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
        entry
    }

    fn fixture() -> Fixture {
        fixture_with_count(1)
    }

    fn fixture_with_count(count: usize) -> Fixture {
        assert!(count > 0);
        let entry = field_entry();
        let layout_id = entry.layout_fingerprint;
        let field_map = FieldMapResource::from_entries(vec![entry.clone()]);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(SCRIPT_TYPE_ID),
            "Game.Health".to_owned(),
            layout_id,
            CallbackMask::NONE,
        );
        script_types.register_field_blob(ScriptTypeId(SCRIPT_TYPE_ID), 4, 4, 4);
        let catalog = discover_script_replication_catalog(&field_map, &script_types).unwrap();

        let mut world = World::new();
        world.insert_resource(script_types);
        world.insert_resource(field_map);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(NetworkEntityRegistry::new());
        let mut entities = Vec::with_capacity(count);
        for index in 0..count {
            let entity = world.spawn();
            let entity_bits = entity_bits(entity);
            let slot = ScriptSlot::new(
                GCHandle(u64::try_from(index).unwrap() + 9),
                entity_bits,
                CallbackMask::NONE,
            );
            let health = (i32::try_from(index).unwrap() + 120).to_le_bytes();
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    ScriptTypeId(SCRIPT_TYPE_ID),
                    ManagedScriptEntry::new(slot, health.to_vec()),
                    health.len(),
                )
                .unwrap();
            entities.push(entity);
        }
        let entity = entities[0];
        Fixture {
            world,
            catalog,
            entity,
            entities,
            layout_id,
        }
    }

    fn bridge_with(peers: &[ConnectionId]) -> ReplicationBridgeSession {
        let bridge = ReplicationBridgeSession::new();
        bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
        for peer in peers {
            bridge.connect_peer(*peer).unwrap();
        }
        bridge
    }

    fn take_message(bridge: &ReplicationBridgeSession) -> (ConnectionId, EcsIrMessage) {
        let length = bridge.next_outbound_len().unwrap().unwrap();
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        let message = decode_ecs_ir_message(&bytes).unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
        (lease.peer, message)
    }

    fn fill_bridge_to_one_free_batch(
        bridge: &ReplicationBridgeSession,
        filler_peers: &[ConnectionId],
    ) {
        assert_eq!(bridge.status().outbound_batches, 0);
        let mut remaining = MAX_REPLICATION_BRIDGE_BATCHES - 1;
        for peer in filler_peers {
            let count = remaining.min(MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER);
            for _ in 0..count {
                bridge.enqueue_outbound(*peer, vec![0]).unwrap();
            }
            remaining -= count;
            if remaining == 0 {
                break;
            }
        }
        assert_eq!(remaining, 0);
    }

    fn drain_snapshot_batches(
        bridge: &ReplicationBridgeSession,
    ) -> Vec<(ConnectionId, EcsIrSnapshotBatch)> {
        let mut snapshots = Vec::new();
        while let Some(length) = bridge.next_outbound_len().unwrap() {
            let mut bytes = vec![0; length];
            let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
            match decode_ecs_ir_message(&bytes) {
                Ok(EcsIrMessage::Snapshot(batch)) => snapshots.push((lease.peer, batch)),
                Ok(message) => panic!("server emitted an unexpected ECS IR message: {message:?}"),
                Err(_) if bytes == [0] => {}
                Err(error) => panic!("server emitted an invalid ECS IR message: {error}"),
            }
            bridge.complete_outbound(lease.id, true).unwrap();
        }
        snapshots
    }

    fn snapshot_keys(batch: &EcsIrSnapshotBatch) -> Vec<EcsIrScriptKey> {
        batch
            .scripts()
            .iter()
            .map(|encoded| {
                let snapshot = decode_script_snapshot(encoded).unwrap();
                EcsIrScriptKey::new(snapshot.entity(), snapshot.script_type_id()).unwrap()
            })
            .collect()
    }

    fn assert_retained_counts(server: &EcsIrServerReplication) {
        assert_eq!(
            server.retained_entities,
            server
                .peers
                .values()
                .map(|baseline| baseline.known_entities.len())
                .sum::<usize>()
        );
        assert_eq!(
            server.retained_script_fingerprints,
            server
                .peers
                .values()
                .map(|baseline| baseline.script_fingerprints.len())
                .sum::<usize>()
        );
    }

    fn run_saturated_phase(
        fixture: &mut Fixture,
        server: &mut EcsIrServerReplication,
        bridge: &ReplicationBridgeSession,
        peers: &[ConnectionId],
        filler_peers: &[ConnectionId],
        mutations: &ScriptMutationBatch,
        mutate_hot_key: bool,
    ) -> (
        HashMap<ConnectionId, BTreeMap<EcsIrScriptKey, usize>>,
        Vec<ConnectionId>,
    ) {
        let mut seen = HashMap::<ConnectionId, BTreeMap<EcsIrScriptKey, usize>>::new();
        let mut progress_order = Vec::new();
        let mut hot_value = 1_000_000i32;
        for _ in 0..128 {
            fill_bridge_to_one_free_batch(bridge, filler_peers);
            let result = server.emit(
                &mut fixture.world,
                &fixture.catalog,
                peers,
                bridge,
                mutations,
            );
            assert_retained_counts(server);
            for (peer, batch) in drain_snapshot_batches(bridge) {
                let keys = snapshot_keys(&batch);
                assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
                if !keys.is_empty() {
                    progress_order.push(peer);
                }
                let peer_seen = seen.entry(peer).or_default();
                for key in keys {
                    *peer_seen.entry(key).or_default() += 1;
                }
            }
            match result {
                Ok(report) if report.journal_covered() => {
                    return (seen, progress_order);
                }
                Ok(report) => {
                    assert!(
                        report.global_backpressure().is_some()
                            || !report.blocked_peers().is_empty()
                    );
                    let every_peer_reached_suffix = peers.iter().all(|peer| {
                        seen.get(peer)
                            .is_some_and(|keys| keys.len() == fixture.entities.len())
                    });
                    if mutate_hot_key && !every_peer_reached_suffix {
                        let entity = fixture.entities[0];
                        set_entity_health(fixture, entity, hot_value);
                        hot_value += 1;
                    }
                }
                Err(error) => panic!("unexpected saturated emission error: {error}"),
            }
        }
        let reference_fingerprints = &server.peers[&peers[0]].script_fingerprints;
        let diagnostics = peers
            .iter()
            .map(|peer| {
                let baseline = &server.peers[peer];
                (
                    *peer,
                    seen.get(peer).map_or(0, BTreeMap::len),
                    seen.get(peer)
                        .map_or(0, |keys| keys.values().copied().sum::<usize>()),
                    baseline.script_fingerprints.len(),
                    baseline
                        .script_fingerprints
                        .iter()
                        .filter(|(key, fingerprint)| {
                            reference_fingerprints.get(key) != Some(fingerprint)
                        })
                        .count(),
                    baseline.initialized,
                    baseline.script_scan_cursor,
                )
            })
            .collect::<Vec<_>>();
        panic!(
            "saturated ECS IR emission did not converge (mutate_hot_key={mutate_hot_key}, diagnostics={diagnostics:?})"
        );
    }

    fn entity_bits(entity: Entity) -> u64 {
        (entity.generation() as u64) << 32 | entity.index() as u64
    }

    fn script_owner(fixture: &Fixture, entity: Entity) -> OwnerKey {
        let attachment_identity = fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap()
            .attachment_identity();
        OwnerKey::script(
            entity_bits(entity),
            SCRIPT_TYPE_ID,
            fixture.layout_id,
            attachment_identity,
        )
        .unwrap()
    }

    fn set_health(fixture: &mut Fixture, health: i32) {
        let entity = fixture.entity;
        set_entity_health(fixture, entity, health);
    }

    fn set_entity_health(fixture: &mut Fixture, entity: Entity, health: i32) {
        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .get_mut(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap()
            .fixed_fields_mut()
            .copy_from_slice(&health.to_le_bytes());
    }

    #[test]
    fn initial_state_is_retained_before_baseline_and_ack_progress() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();

        let report = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(report.journal_covered());
        assert_eq!(report.ready_peers(), &[peer]);
        assert_eq!(report.retained_chunks(), 1);
        assert!(report.retained_bytes() > 0);
        assert_eq!(server.last_retained_sequence(peer), NonZeroU64::new(1));

        let (emitted_peer, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
            panic!("expected snapshot")
        };
        assert_eq!(emitted_peer, peer);
        assert_eq!(batch.sequence(), NonZeroU64::MIN);
        assert_eq!(batch.spawns().len(), 1);
        assert_eq!(batch.scripts().len(), 1);
        let script = decode_script_snapshot(&batch.scripts()[0]).unwrap();
        assert_eq!(script.script_type_id(), SCRIPT_TYPE_ID);
        assert_eq!(script.entity(), batch.spawns()[0]);
        assert_eq!(script.fields()[0].bytes(), &120i32.to_le_bytes());

        assert!(server.acknowledge(peer, NonZeroU64::MIN).unwrap());
        assert!(!server.acknowledge(peer, NonZeroU64::MIN).unwrap());
        assert_eq!(
            server.acknowledge(peer, NonZeroU64::new(2).unwrap()),
            Err(EcsIrServerError::AckBeyondRetained {
                peer,
                retained: NonZeroU64::MIN,
                received: NonZeroU64::new(2).unwrap(),
            })
        );
    }

    #[test]
    fn journal_and_reference_owner_mutations_emit_full_selected_script_snapshots() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);

        let script_owner = script_owner(&fixture, fixture.entity);
        let mutations = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: Vec::new(),
            fields: vec![ScriptFieldMutation {
                owner: script_owner,
                field_id: 1,
            }],
        };
        let unchanged = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &mutations,
            )
            .unwrap();
        assert!(unchanged.journal_covered());
        assert_eq!(unchanged.retained_chunks(), 0);
        assert_eq!(bridge.next_outbound_len().unwrap(), None);

        set_health(&mut fixture, 121);
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &mutations,
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
            panic!("expected script mutation snapshot")
        };
        assert!(batch.spawns().is_empty());
        assert_eq!(batch.scripts().len(), 1);

        let reference_owner =
            OwnerKey::reference(entity_bits(fixture.entity), 99, 100, 101, 1).unwrap();
        let mutations = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: vec![reference_owner],
            fields: Vec::new(),
        };
        set_health(&mut fixture, 122);
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &mutations,
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
            panic!("expected reference-owner snapshot")
        };
        assert_eq!(batch.scripts().len(), 1);
    }

    #[test]
    fn stale_attachment_mutations_do_not_dirty_replacement_storage() {
        let mut fixture = fixture();
        let stale_owner = script_owner(&fixture, fixture.entity);
        let replacement_slot = ScriptSlot::new(
            GCHandle(99),
            entity_bits(fixture.entity),
            CallbackMask::NONE,
        );
        let scripts = fixture.world.resource_mut::<ManagedScriptStore>();
        scripts
            .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        scripts
            .insert(
                fixture.entity,
                ScriptTypeId(SCRIPT_TYPE_ID),
                ManagedScriptEntry::new(replacement_slot, 321i32.to_le_bytes().to_vec()),
                std::mem::size_of::<i32>(),
            )
            .unwrap();

        let current = collect_current_scripts(&mut fixture.world, &fixture.catalog).unwrap();
        let stale = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: vec![stale_owner],
            fields: Vec::new(),
        };
        assert!(collect_dirty_scripts(&stale, &fixture.catalog, &current)
            .unwrap()
            .is_empty());

        let live = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: vec![script_owner(&fixture, fixture.entity)],
            fields: Vec::new(),
        };
        assert_eq!(
            collect_dirty_scripts(&live, &fixture.catalog, &current)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn omitted_schema_peer_loses_baseline_and_receives_full_state_when_ready_again() {
        let mut fixture = fixture();
        let first = ConnectionId(7);
        let second = ConnectionId(8);
        let bridge = bridge_with(&[first, second]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[first],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);

        let empty = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(empty.journal_covered());
        assert_eq!(server.peer_count(), 0);
        assert_eq!(server.retained_entities, 0);
        assert_eq!(server.retained_script_fingerprints, 0);

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[first, second],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (peer_a, EcsIrMessage::Snapshot(batch_a)) = take_message(&bridge) else {
            panic!("expected first full state")
        };
        let (peer_b, EcsIrMessage::Snapshot(batch_b)) = take_message(&bridge) else {
            panic!("expected second full state")
        };
        let mut emitted_peers = [peer_a, peer_b];
        emitted_peers.sort_unstable_by_key(|peer| peer.0);
        assert_eq!(emitted_peers, [first, second]);
        assert_eq!(batch_a.spawns().len(), 1);
        assert_eq!(batch_b.spawns().len(), 1);
    }

    #[test]
    fn removing_the_last_replicated_script_emits_only_a_stable_identity_despawn() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(initial)) = take_message(&bridge) else {
            panic!("expected initial state")
        };
        let identity = initial.spawns()[0];
        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
            panic!("expected despawn")
        };
        assert_eq!(batch.despawns(), &[identity]);
        assert!(batch.removed_scripts().is_empty());
        assert!(batch.scripts().is_empty());
    }

    #[test]
    fn unchanged_membership_is_compared_once_and_many_peers_take_constant_work() {
        let script_count = 64;
        let mut fixture = fixture_with_count(script_count);
        let peers = (7..15).map(ConnectionId).collect::<Vec<_>>();
        let bridge = bridge_with(&peers);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        drain_snapshot_batches(&bridge);

        let unchanged = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();

        assert_eq!(unchanged.retained_chunks(), 0);
        assert_eq!(server.last_emit_work.membership_rebuilds, 0);
        assert_eq!(
            server.last_emit_work.membership_entity_keys_compared,
            script_count
        );
        assert_eq!(
            server.last_emit_work.membership_script_keys_compared,
            script_count
        );
        assert_eq!(server.last_emit_work.fast_path_peers, peers.len());
        assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
        assert_eq!(server.last_emit_work.peer_snapshot_candidates_walked, 0);
        assert_eq!(server.last_emit_work.snapshot_materializations, 0);
        assert_eq!(bridge.next_outbound_len().unwrap(), None);
    }

    #[test]
    fn dirty_subset_uses_cached_ranks_without_per_peer_full_order_scans() {
        let script_count = 128;
        let mut fixture = fixture_with_count(script_count);
        let peers = (7..11).map(ConnectionId).collect::<Vec<_>>();
        let bridge = bridge_with(&peers);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        drain_snapshot_batches(&bridge);

        let dirty_entity = fixture.entities[17];
        set_entity_health(&mut fixture, dirty_entity, 77_777);
        let dirty = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: vec![script_owner(&fixture, dirty_entity)],
            fields: Vec::new(),
        };
        let report = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &dirty,
            )
            .unwrap();

        assert_eq!(report.retained_chunks(), peers.len());
        assert_eq!(
            server.last_emit_work.membership_script_keys_compared,
            script_count
        );
        assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
        assert_eq!(
            server.last_emit_work.peer_snapshot_candidates_walked,
            peers.len()
        );
        assert_eq!(server.last_emit_work.snapshot_materializations, 1);
        let batches = drain_snapshot_batches(&bridge);
        assert_eq!(batches.len(), peers.len());
        assert!(batches
            .iter()
            .all(|(_, batch)| snapshot_keys(batch).len() == 1));
    }

    #[test]
    fn unchanged_new_peer_and_membership_change_reconcile_exactly() {
        let mut fixture = fixture_with_count(2);
        let first = ConnectionId(7);
        let second = ConnectionId(8);
        let peers = [first, second];
        let bridge = bridge_with(&peers);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[first],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);

        let joined = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(joined.retained_chunks(), 1);
        assert_eq!(server.last_emit_work.membership_rebuilds, 0);
        assert_eq!(server.last_emit_work.fast_path_peers, 1);
        assert!(server.last_emit_work.peer_membership_keys_walked > 0);
        let (joined_peer, EcsIrMessage::Snapshot(joined_batch)) = take_message(&bridge) else {
            panic!("expected new peer full reconciliation")
        };
        assert_eq!(joined_peer, second);
        assert_eq!(joined_batch.spawns().len(), 2);
        assert_eq!(joined_batch.scripts().len(), 2);

        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .remove(fixture.entities[1], ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        let changed = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(changed.retained_chunks(), peers.len());
        assert_eq!(server.last_emit_work.membership_rebuilds, 1);
        assert_eq!(server.last_emit_work.fast_path_peers, 0);
        let batches = drain_snapshot_batches(&bridge);
        assert_eq!(batches.len(), peers.len());
        assert!(batches.iter().all(|(_, batch)| batch.despawns().len() == 1));
        for peer in peers {
            assert_eq!(
                server.peers[&peer].fully_emitted_membership_revision,
                server.membership.revision
            );
        }
    }

    #[test]
    fn saturated_initial_and_dirty_scans_reach_every_suffix_for_every_peer() {
        let script_count = MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1;
        let mut fixture = fixture_with_count(script_count);
        let peers = [ConnectionId(7), ConnectionId(8)];
        let filler_peers = (100..116).map(ConnectionId).collect::<Vec<_>>();
        let connected_peers = peers
            .iter()
            .chain(&filler_peers)
            .copied()
            .collect::<Vec<_>>();
        let bridge = bridge_with(&connected_peers);
        let mut server = EcsIrServerReplication::new();

        let (initial_seen, initial_order) = run_saturated_phase(
            &mut fixture,
            &mut server,
            &bridge,
            &peers,
            &filler_peers,
            &ScriptMutationBatch::default(),
            false,
        );
        assert!(initial_order.len() >= 2);
        assert_ne!(initial_order[0], initial_order[1]);
        for peer in peers {
            let seen = &initial_seen[&peer];
            assert_eq!(seen.len(), script_count);
            assert!(seen.values().all(|count| *count == 1));
            assert_eq!(
                server.peers[&peer].fully_emitted_membership_revision,
                server.membership.revision
            );
        }

        let entities = fixture.entities.clone();
        for (index, entity) in entities.iter().copied().enumerate() {
            set_entity_health(
                &mut fixture,
                entity,
                i32::try_from(index).unwrap() + 100_000,
            );
        }
        let dirty = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: entities
                .iter()
                .map(|entity| script_owner(&fixture, *entity))
                .collect(),
            fields: Vec::new(),
        };
        let (dirty_seen, dirty_order) = run_saturated_phase(
            &mut fixture,
            &mut server,
            &bridge,
            &peers,
            &filler_peers,
            &dirty,
            true,
        );
        assert!(dirty_order.len() >= 2);
        assert_ne!(dirty_order[0], dirty_order[1]);
        for peer in peers {
            let seen = &dirty_seen[&peer];
            assert_eq!(seen.len(), script_count);
            let highest = *seen.keys().max().unwrap();
            assert!(seen[&highest] >= 1);
            assert!(seen.values().all(|count| *count >= 1));
            assert_eq!(
                server.peers[&peer].fully_emitted_membership_revision,
                server.membership.revision
            );
        }

        let unchanged_full_resync = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &peers,
                &bridge,
                &ScriptMutationBatch {
                    full_resync_required: true,
                    owner_resyncs: Vec::new(),
                    fields: Vec::new(),
                },
            )
            .unwrap();
        assert!(unchanged_full_resync.journal_covered());
        assert_eq!(unchanged_full_resync.retained_chunks(), 0);
        assert_eq!(bridge.next_outbound_len().unwrap(), None);
    }

    #[test]
    fn reference_identities_reuse_across_scripts_and_reset_for_owner_or_despawn() {
        let network_entity = NetworkEntityId::new(1).unwrap();
        let reference_schema =
            FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
        let first_table = ScriptReferenceTable::new(reference_schema.clone());
        let replacement_table = ScriptReferenceTable::new(reference_schema);
        let source = ReferenceId::new(11).unwrap();
        let other_source = ReferenceId::new(12).unwrap();
        let mut identities = ServerReferenceIdentities::default();

        let first = identities
            .network_id_for(network_entity, first_table.owner(), source)
            .unwrap();
        let reused_by_another_script = identities
            .network_id_for(network_entity, first_table.owner(), source)
            .unwrap();
        let other = identities
            .network_id_for(network_entity, first_table.owner(), other_source)
            .unwrap();
        assert_eq!(reused_by_another_script, first);
        assert_ne!(other, first);
        assert_eq!(identities.total_assignments, 2);

        let after_owner_replacement = identities
            .network_id_for(network_entity, replacement_table.owner(), source)
            .unwrap();
        assert_ne!(after_owner_replacement, first);
        let state = &identities.entities[&network_entity];
        assert_eq!(state.assignments.len(), 1);
        assert_eq!(identities.total_assignments, 1);
        assert!(state
            .assignments
            .contains_key(&(replacement_table.owner(), source)));

        identities.retain_entities(&BTreeSet::new());
        assert!(identities.entities.is_empty());
        assert_eq!(identities.total_assignments, 0);
    }

    #[test]
    fn reference_identity_state_enforces_the_per_entity_bound() {
        let network_entity = NetworkEntityId::new(1).unwrap();
        let reference_schema =
            FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
        let table = ScriptReferenceTable::new(reference_schema);
        let mut identities = ServerReferenceIdentities::default();
        for raw in 1..=MAX_NETWORK_REFERENCES_PER_ENTITY {
            identities
                .network_id_for(
                    network_entity,
                    table.owner(),
                    ReferenceId::new(u64::try_from(raw).unwrap()).unwrap(),
                )
                .unwrap();
        }
        assert_eq!(
            identities.network_id_for(
                network_entity,
                table.owner(),
                ReferenceId::new(u64::try_from(MAX_NETWORK_REFERENCES_PER_ENTITY).unwrap() + 1,)
                    .unwrap(),
            ),
            Err(EcsIrServerError::ReferenceIdentityCapacity {
                entity: network_entity,
                limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            })
        );
    }

    #[test]
    fn reference_identity_allocator_reports_exhaustion_without_panicking() {
        let network_entity = NetworkEntityId::new(1).unwrap();
        let reference_schema =
            FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
        let table = ScriptReferenceTable::new(reference_schema);
        let mut identities = ServerReferenceIdentities::default();
        identities
            .entities
            .entry(network_entity)
            .or_default()
            .next_network_id = NonZeroU64::new(MAX_NETWORK_REFERENCE_ID);

        assert_eq!(
            identities
                .network_id_for(network_entity, table.owner(), ReferenceId::new(1).unwrap(),)
                .unwrap()
                .get(),
            MAX_NETWORK_REFERENCE_ID
        );
        assert_eq!(
            identities.network_id_for(network_entity, table.owner(), ReferenceId::new(2).unwrap(),),
            Err(EcsIrServerError::ReferenceIdentityExhausted {
                entity: network_entity,
            })
        );
    }

    #[test]
    fn aggregate_budget_projection_has_exact_boundary_and_replacement_semantics() {
        assert_eq!(
            projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_ENTITIES, 1, 1,),
            Ok(MAX_ECS_IR_SERVER_RETAINED_ENTITIES)
        );
        assert_eq!(
            projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_ENTITIES, 0, 1,),
            Ok(MAX_ECS_IR_SERVER_RETAINED_ENTITIES + 1)
        );
        assert_eq!(
            projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS, 7, 3,),
            Ok(MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS - 4)
        );
    }

    #[test]
    fn removing_peer_releases_aggregate_baseline_budget_for_reuse() {
        let mut fixture = fixture();
        let first = ConnectionId(7);
        let second = ConnectionId(8);
        let bridge = bridge_with(&[first, second]);
        let mut server = EcsIrServerReplication::new();

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[first],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);
        assert_eq!(server.retained_entities, 1);
        assert_eq!(server.retained_script_fingerprints, 1);

        assert!(server.remove_peer(first));
        assert_eq!(server.retained_entities, 0);
        assert_eq!(server.retained_script_fingerprints, 0);

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[second],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);
        assert_eq!(server.retained_entities, 1);
        assert_eq!(server.retained_script_fingerprints, 1);
        assert_retained_counts(&server);
    }

    #[test]
    fn stale_cursor_cannot_rotate_new_dependencies_behind_known_updates() {
        let entity = NetworkEntityId::new(1).unwrap();
        let dependent = EcsIrScriptKey::new(entity, 1).unwrap();
        let prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
        let known_update = EcsIrScriptKey::new(entity, 3).unwrap();
        let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new()), (3, Vec::new())]);
        let order = order_script_keys(
            BTreeSet::from([dependent, prerequisite, known_update]),
            &dependencies,
            ScriptDependencyDirection::PrerequisitesFirst,
        )
        .unwrap();
        let baseline = PeerBaseline {
            script_fingerprints: BTreeMap::from([(
                known_update,
                ScriptSnapshotFingerprint {
                    digest: 3,
                    encoded_len: 1,
                },
            )]),
            script_scan_cursor: Some(dependent),
            ..PeerBaseline::default()
        };
        let membership = ServerMembershipCache {
            revision: Some(NonZeroU64::MIN),
            entities: BTreeSet::from([entity]),
            snapshot_ranks: order
                .iter()
                .copied()
                .enumerate()
                .map(|(rank, key)| (key, rank))
                .collect(),
            snapshot_order: order,
        };

        assert_eq!(
            order_peer_snapshot_candidates(
                &membership,
                &BTreeSet::from([dependent, prerequisite, known_update]),
                &baseline,
            ),
            vec![prerequisite, dependent, known_update]
        );
    }

    #[test]
    fn byte_boundary_splits_transitive_replicated_prerequisite_before_inverse_id_dependent() {
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let entity = NetworkEntityId::new(1).unwrap();
        let dependent = EcsIrScriptKey::new(entity, 1).unwrap();
        let prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
        let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new())]);
        let order = order_script_keys(
            BTreeSet::from([dependent, prerequisite]),
            &dependencies,
            ScriptDependencyDirection::PrerequisitesFirst,
        )
        .unwrap();
        assert_eq!(order, vec![prerequisite, dependent]);

        let mut baseline = PeerBaseline::default();
        let mut pending = PendingChunk::new();
        pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 5;
        let mut report = PeerEmission {
            chunks: 0,
            bytes: 0,
        };
        for key in order {
            let bytes = vec![u8::try_from(key.script_type_id()).unwrap()];
            push_change(
                Change::Script(key, ScriptSnapshotFingerprint::from_encoded(&bytes), bytes),
                peer,
                &mut baseline,
                &mut pending,
                &bridge,
                &mut report,
            )
            .unwrap();
        }

        assert_eq!(report.chunks, 1);
        assert_eq!(
            baseline
                .script_fingerprints
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![prerequisite]
        );
        let (_, EcsIrMessage::Snapshot(first)) = take_message(&bridge) else {
            panic!("expected prerequisite snapshot")
        };
        assert_eq!(first.scripts(), &[vec![2]]);

        flush_chunk(peer, &mut baseline, &mut pending, &bridge, &mut report).unwrap();
        let (_, EcsIrMessage::Snapshot(second)) = take_message(&bridge) else {
            panic!("expected dependent snapshot")
        };
        assert_eq!(second.scripts(), &[vec![1]]);
        assert_eq!(second.sequence(), NonZeroU64::new(2).unwrap());
    }

    #[test]
    fn byte_boundary_splits_inverse_id_dependent_removal_before_transitive_prerequisite() {
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let entity = NetworkEntityId::new(1).unwrap();
        let prerequisite = EcsIrScriptKey::new(entity, 1).unwrap();
        let dependent = EcsIrScriptKey::new(entity, 2).unwrap();
        let dependencies = BTreeMap::from([(1, Vec::new()), (2, vec![1])]);
        let order = order_script_keys(
            BTreeSet::from([prerequisite, dependent]),
            &dependencies,
            ScriptDependencyDirection::DependentsFirst,
        )
        .unwrap();
        assert_eq!(order, vec![dependent, prerequisite]);

        let mut baseline = PeerBaseline {
            initialized: true,
            known_entities: BTreeSet::from([entity]),
            script_fingerprints: BTreeMap::from([
                (
                    prerequisite,
                    ScriptSnapshotFingerprint {
                        digest: 1,
                        encoded_len: 1,
                    },
                ),
                (
                    dependent,
                    ScriptSnapshotFingerprint {
                        digest: 2,
                        encoded_len: 1,
                    },
                ),
            ]),
            ..PeerBaseline::default()
        };
        let mut pending = PendingChunk::new();
        pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 16;
        let mut report = PeerEmission {
            chunks: 0,
            bytes: 0,
        };
        for key in order {
            push_change(
                Change::Remove(key),
                peer,
                &mut baseline,
                &mut pending,
                &bridge,
                &mut report,
            )
            .unwrap();
        }

        assert_eq!(report.chunks, 1);
        assert_eq!(
            baseline
                .script_fingerprints
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![prerequisite]
        );
        let (_, EcsIrMessage::Snapshot(first)) = take_message(&bridge) else {
            panic!("expected dependent removal")
        };
        assert_eq!(first.removed_scripts(), &[dependent]);

        flush_chunk(peer, &mut baseline, &mut pending, &bridge, &mut report).unwrap();
        let (_, EcsIrMessage::Snapshot(second)) = take_message(&bridge) else {
            panic!("expected prerequisite removal")
        };
        assert_eq!(second.removed_scripts(), &[prerequisite]);
        assert_eq!(second.sequence(), NonZeroU64::new(2).unwrap());
    }

    #[test]
    fn inverse_id_dependency_pairs_are_canonicalized_within_atomic_batches() {
        let peer = ConnectionId(7);
        let entity = NetworkEntityId::new(1).unwrap();
        let add_dependent = EcsIrScriptKey::new(entity, 1).unwrap();
        let add_prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
        let add_dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new())]);
        let add_order = order_script_keys(
            BTreeSet::from([add_dependent, add_prerequisite]),
            &add_dependencies,
            ScriptDependencyDirection::PrerequisitesFirst,
        )
        .unwrap();
        let add_bridge = bridge_with(&[peer]);
        let mut add_baseline = PeerBaseline::default();
        let mut add_pending = PendingChunk::new();
        let mut add_report = PeerEmission {
            chunks: 0,
            bytes: 0,
        };
        for key in add_order {
            let bytes = vec![u8::try_from(key.script_type_id()).unwrap()];
            push_change(
                Change::Script(key, ScriptSnapshotFingerprint::from_encoded(&bytes), bytes),
                peer,
                &mut add_baseline,
                &mut add_pending,
                &add_bridge,
                &mut add_report,
            )
            .unwrap();
        }
        assert_eq!(add_report.chunks, 0);
        flush_chunk(
            peer,
            &mut add_baseline,
            &mut add_pending,
            &add_bridge,
            &mut add_report,
        )
        .unwrap();
        let (_, EcsIrMessage::Snapshot(add_batch)) = take_message(&add_bridge) else {
            panic!("expected atomic addition batch")
        };
        assert_eq!(add_batch.scripts(), &[vec![1], vec![2]]);

        let remove_prerequisite = EcsIrScriptKey::new(entity, 1).unwrap();
        let remove_dependent = EcsIrScriptKey::new(entity, 2).unwrap();
        let remove_dependencies = BTreeMap::from([(1, Vec::new()), (2, vec![1])]);
        let remove_order = order_script_keys(
            BTreeSet::from([remove_prerequisite, remove_dependent]),
            &remove_dependencies,
            ScriptDependencyDirection::DependentsFirst,
        )
        .unwrap();
        let remove_bridge = bridge_with(&[peer]);
        let mut remove_baseline = PeerBaseline {
            initialized: true,
            known_entities: BTreeSet::from([entity]),
            script_fingerprints: BTreeMap::from([
                (
                    remove_prerequisite,
                    ScriptSnapshotFingerprint {
                        digest: 1,
                        encoded_len: 1,
                    },
                ),
                (
                    remove_dependent,
                    ScriptSnapshotFingerprint {
                        digest: 2,
                        encoded_len: 1,
                    },
                ),
            ]),
            ..PeerBaseline::default()
        };
        let mut remove_pending = PendingChunk::new();
        let mut remove_report = PeerEmission {
            chunks: 0,
            bytes: 0,
        };
        for key in remove_order {
            push_change(
                Change::Remove(key),
                peer,
                &mut remove_baseline,
                &mut remove_pending,
                &remove_bridge,
                &mut remove_report,
            )
            .unwrap();
        }
        assert_eq!(remove_report.chunks, 0);
        flush_chunk(
            peer,
            &mut remove_baseline,
            &mut remove_pending,
            &remove_bridge,
            &mut remove_report,
        )
        .unwrap();
        let (_, EcsIrMessage::Snapshot(remove_batch)) = take_message(&remove_bridge) else {
            panic!("expected atomic removal batch")
        };
        assert_eq!(
            remove_batch.removed_scripts(),
            &[remove_prerequisite, remove_dependent]
        );
    }

    fn removal_baseline(count: usize) -> (PeerBaseline, Vec<EcsIrScriptKey>) {
        let entity = NetworkEntityId::new(1).unwrap();
        let keys = (1..=count)
            .map(|script_type_id| EcsIrScriptKey::new(entity, script_type_id as u64).unwrap())
            .collect::<Vec<_>>();
        let baseline = PeerBaseline {
            initialized: true,
            fully_emitted_membership_revision: None,
            fully_emitted_interest_source: None,
            known_entities: BTreeSet::from([entity]),
            script_fingerprints: keys
                .iter()
                .copied()
                .map(|key| {
                    (
                        key,
                        ScriptSnapshotFingerprint {
                            digest: key.script_type_id() as u128,
                            encoded_len: 1,
                        },
                    )
                })
                .collect(),
            script_scan_cursor: None,
            next_sequence: Some(NonZeroU64::MIN),
            last_retained_sequence: None,
            last_acknowledged_sequence: None,
        };
        (baseline, keys)
    }

    fn empty_current_scripts() -> CurrentScripts {
        CurrentScripts {
            scripts: BTreeMap::new(),
            dependencies: BTreeMap::new(),
            local_keys: HashMap::new(),
            entity_scripts: HashMap::new(),
            #[cfg(feature = "interest")]
            network_entities: HashMap::new(),
            local_entities: BTreeMap::new(),
            entities: BTreeSet::new(),
        }
    }

    #[test]
    fn membership_revision_advances_only_on_exact_change_and_checks_exhaustion() {
        let mut membership = ServerMembershipCache::default();
        let mut current = empty_current_scripts();
        let mut work = ServerEmitWork::default();
        let initial = membership.reconcile(&current, &mut work).unwrap();
        assert_eq!(initial, NonZeroU64::MIN);
        assert_eq!(work.membership_rebuilds, 1);

        let mut unchanged_work = ServerEmitWork::default();
        assert_eq!(
            membership.reconcile(&current, &mut unchanged_work),
            Ok(initial)
        );
        assert_eq!(unchanged_work.membership_rebuilds, 0);

        membership.revision = NonZeroU64::new(u64::MAX);
        current.entities.insert(NetworkEntityId::new(1).unwrap());
        assert_eq!(
            membership.reconcile(&current, &mut ServerEmitWork::default()),
            Err(EcsIrServerError::MembershipRevisionExhausted)
        );
        assert_eq!(membership.revision, NonZeroU64::new(u64::MAX));
        assert!(membership.entities.is_empty());
        assert!(membership.snapshot_order.is_empty());
        assert!(membership.snapshot_ranks.is_empty());
    }

    #[test]
    fn aggregate_baseline_errors_identify_only_the_offending_peer() {
        let peer = ConnectionId(19);
        let mut server = EcsIrServerReplication::new();
        let baseline = PeerBaseline::default();
        let mut current = empty_current_scripts();
        current.entities.insert(NetworkEntityId::new(1).unwrap());
        server.retained_entities = MAX_ECS_IR_SERVER_RETAINED_ENTITIES;
        assert_eq!(
            server.preflight_peer_baseline(peer, &baseline, current.entities.len(), 0),
            Err(EcsIrServerError::AggregatePeerEntityBaselineLimit {
                peer,
                projected: MAX_ECS_IR_SERVER_RETAINED_ENTITIES + 1,
                limit: MAX_ECS_IR_SERVER_RETAINED_ENTITIES,
            })
        );

        server.retained_entities = 0;
        server.retained_script_fingerprints = MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS;
        current.entities.clear();
        current.scripts.insert(
            EcsIrScriptKey::new(NetworkEntityId::new(1).unwrap(), 1).unwrap(),
            RuntimeScriptStorage {
                entity: Entity::new(1, 0),
                attachment_identity: 1,
            },
        );
        assert_eq!(
            server.preflight_peer_baseline(peer, &baseline, 0, current.scripts.len()),
            Err(EcsIrServerError::AggregatePeerScriptBaselineLimit {
                peer,
                projected: MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS + 1,
                limit: MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS,
            })
        );
    }

    #[test]
    fn live_required_storage_validation_follows_nonreplicated_transitive_requirements() {
        const ROOT: u64 = 0x1001;
        const HELPER: u64 = 0x1002;
        const LEAF: u64 = 0x1003;

        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(ROOT),
            "Game.Root".to_owned(),
            1,
            CallbackMask::NONE,
        );
        script_types.register(
            ScriptTypeId(HELPER),
            "Game.Helper".to_owned(),
            2,
            CallbackMask::NONE,
        );
        script_types.register(
            ScriptTypeId(LEAF),
            "Game.Leaf".to_owned(),
            3,
            CallbackMask::NONE,
        );
        script_types.set_required_components(ScriptTypeId(ROOT), vec![ScriptTypeId(HELPER)]);
        script_types.set_required_components(ScriptTypeId(HELPER), vec![ScriptTypeId(LEAF)]);

        let mut world = World::new();
        world.insert_resource(ManagedScriptStore::new());
        let entity = world.spawn();
        let root = ScriptSlot::new(GCHandle(1), entity_bits(entity), CallbackMask::NONE);
        let helper = ScriptSlot::new(GCHandle(2), entity_bits(entity), CallbackMask::NONE);
        let scripts = world.resource_mut::<ManagedScriptStore>();
        scripts
            .insert(
                entity,
                ScriptTypeId(ROOT),
                ManagedScriptEntry::new(root, Vec::new()),
                0,
            )
            .unwrap();
        scripts
            .insert(
                entity,
                ScriptTypeId(HELPER),
                ManagedScriptEntry::new(helper, Vec::new()),
                0,
            )
            .unwrap();

        assert_eq!(
            validate_live_required_script_storage(
                &script_types,
                world.resource::<ManagedScriptStore>(),
                &[(entity, ROOT, 1)],
            ),
            Err(EcsIrServerError::MissingLiveRequiredScript {
                entity,
                script_type_id: ROOT,
                required_type_id: LEAF,
            })
        );
    }

    #[cfg(feature = "interest")]
    #[test]
    fn interest_leave_and_reentry_despawn_then_full_spawn_with_stable_identity() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();
        fixture
            .world
            .resource_mut::<NetworkEntityRegistry>()
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [fixture.entity])
            .unwrap();
        let stable_id = fixture
            .world
            .resource::<NetworkEntityRegistry>()
            .id_for(fixture.entity)
            .unwrap();

        let mut tracker = InterestTracker::new(InterestConfig::new(10.0));
        tracker.add_client(peer);
        tracker.track_entity(fixture.entity, Vec3::ZERO);
        tracker.set_view_origin(peer, Vec3::ZERO);
        tracker.tick(&World::new());
        fixture.world.insert_resource(tracker);

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(initial)) = take_message(&bridge) else {
            panic!("expected initial interest snapshot")
        };
        assert_eq!(initial.spawns(), &[stable_id]);
        assert_eq!(initial.scripts().len(), 1);

        let mut tracker = fixture.world.remove_resource::<InterestTracker>().unwrap();
        tracker.update_position(fixture.entity, Vec3::new(100.0, 0.0, 0.0));
        tracker.tick(&World::new());
        fixture.world.insert_resource(tracker);
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(left)) = take_message(&bridge) else {
            panic!("expected interest-leave snapshot")
        };
        assert_eq!(left.despawns(), &[stable_id]);
        assert!(left.removed_scripts().is_empty());
        assert!(left.scripts().is_empty());
        let registry = fixture.world.resource::<NetworkEntityRegistry>();
        assert_eq!(registry.id_for(fixture.entity), Some(stable_id));
        assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, fixture.entity));
        assert!(registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity));

        let mut tracker = fixture.world.remove_resource::<InterestTracker>().unwrap();
        tracker.update_position(fixture.entity, Vec3::ZERO);
        tracker.tick(&World::new());
        fixture.world.insert_resource(tracker);
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(reentered)) = take_message(&bridge) else {
            panic!("expected interest-reentry snapshot")
        };
        assert_eq!(reentered.spawns(), &[stable_id]);
        assert_eq!(reentered.scripts().len(), 1);

        let unchanged = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(unchanged.retained_chunks(), 0);
        assert_eq!(server.last_emit_work.fast_path_peers, 1);
        assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
        assert_eq!(server.last_emit_work.peer_snapshot_candidates_walked, 0);
    }

    #[cfg(feature = "interest")]
    #[test]
    fn interest_tracker_replacement_cannot_reuse_a_stale_membership_revision() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();

        let mut first = InterestTracker::new(InterestConfig::new(10.0));
        first.add_client(peer);
        first.track_entity(fixture.entity, Vec3::ZERO);
        first.set_view_origin(peer, Vec3::ZERO);
        first.tick(&World::new());
        let first_revision = first.client_revision(peer);
        fixture.world.insert_resource(first);

        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        let (_, EcsIrMessage::Snapshot(initial)) = take_message(&bridge) else {
            panic!("expected initial interest snapshot")
        };
        assert_eq!(initial.scripts().len(), 1);

        let unrelated = fixture.world.spawn();
        let mut replacement = InterestTracker::new(InterestConfig::new(10.0));
        replacement.add_client(peer);
        replacement.track_entity(unrelated, Vec3::ZERO);
        replacement.set_view_origin(peer, Vec3::ZERO);
        replacement.tick(&World::new());
        assert_eq!(replacement.client_revision(peer), first_revision);
        fixture.world.insert_resource(replacement);

        let emission = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();

        assert_eq!(emission.retained_chunks(), 1);
        let (_, EcsIrMessage::Snapshot(reconciled)) = take_message(&bridge) else {
            panic!("expected replacement interest snapshot")
        };
        assert_eq!(reconciled.despawns().len(), 1);
        assert!(reconciled.scripts().is_empty());
    }

    #[test]
    fn saturated_first_peer_does_not_block_healthy_suffix_in_the_same_emit() {
        let mut fixture = fixture();
        let blocked = ConnectionId(7);
        let healthy = ConnectionId(8);
        let bridge = bridge_with(&[blocked, healthy]);
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge.enqueue_outbound(blocked, vec![0]).unwrap();
        }
        let mut server = EcsIrServerReplication::new();

        let emission = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[blocked, healthy],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();

        assert_eq!(emission.blocked_peers(), &[blocked]);
        assert!(emission.terminal_failures().is_empty());
        assert!(!emission.journal_covered());
        assert_eq!(emission.retained_chunks(), 1);
        let snapshots = drain_snapshot_batches(&bridge);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].0, healthy);
        assert_eq!(snapshots[0].1.scripts().len(), 1);
        assert!(!server.peers[&blocked].initialized);
        assert!(server.peers[&healthy].initialized);
    }

    #[test]
    fn stale_ready_peer_is_partitioned_without_blocking_a_connected_peer() {
        let mut fixture = fixture();
        let departed = ConnectionId(7);
        let healthy = ConnectionId(8);
        let bridge = bridge_with(&[departed, healthy]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[departed, healthy],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
        assert!(bridge.disconnect_peer(departed));
        set_health(&mut fixture, 222);
        let owner = script_owner(&fixture, fixture.entity);
        let mutations = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: Vec::new(),
            fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
        };

        let emission = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[departed, healthy],
                &bridge,
                &mutations,
            )
            .unwrap();

        assert_eq!(emission.ready_peers(), &[healthy]);
        assert!(emission.journal_covered());
        assert!(!server.peers.contains_key(&departed));
        let snapshots = drain_snapshot_batches(&bridge);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].0, healthy);
        assert_eq!(snapshots[0].1.scripts().len(), 1);
    }

    #[test]
    fn onboarding_resumes_after_exceeding_the_remaining_peer_queue_budget() {
        let mut fixture = fixture_with_count(MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1);
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER - 1 {
            bridge.enqueue_outbound(peer, vec![0]).unwrap();
        }
        let mut server = EcsIrServerReplication::new();

        let partial = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(partial.blocked_peers(), &[peer]);
        assert!(!partial.journal_covered());
        assert_eq!(partial.retained_chunks(), 1);
        assert!(server.peers[&peer]
            .fully_emitted_membership_revision
            .is_none());
        let first = drain_snapshot_batches(&bridge);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1.scripts().len(), MAX_SCRIPT_SNAPSHOTS_PER_BATCH);

        let completed = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(completed.blocked_peers().is_empty());
        assert!(completed.journal_covered());
        assert_eq!(completed.retained_chunks(), 1);
        let continuation = drain_snapshot_batches(&bridge);
        assert_eq!(continuation.len(), 1);
        assert_eq!(continuation[0].1.scripts().len(), 1);
        assert!(server.peers[&peer].initialized);
        assert!(server.peers[&peer].fully_emitted_interest_source.is_some());
    }

    #[test]
    fn terminal_peer_failure_is_reported_without_stopping_healthy_suffix() {
        let mut fixture = fixture();
        let offender = ConnectionId(7);
        let healthy = ConnectionId(8);
        let bridge = bridge_with(&[offender, healthy]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[offender, healthy],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
        let offender_baseline = server.peers.get_mut(&offender).unwrap();
        offender_baseline.next_sequence = None;
        offender_baseline.last_retained_sequence = NonZeroU64::new(u64::MAX);
        set_health(&mut fixture, 333);
        let owner = script_owner(&fixture, fixture.entity);
        let mutations = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: Vec::new(),
            fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
        };

        let emission = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[offender, healthy],
                &bridge,
                &mutations,
            )
            .unwrap();

        assert!(emission.blocked_peers().is_empty());
        assert!(emission.journal_covered());
        assert_eq!(emission.terminal_failures().len(), 1);
        assert_eq!(emission.terminal_failures()[0].peer(), offender);
        assert_eq!(
            emission.terminal_failures()[0].error(),
            &EcsIrServerError::SequenceExhausted
        );
        assert!(!server.peers.contains_key(&offender));
        assert!(server.peers.contains_key(&healthy));
        assert_eq!(server.retained_entities, 1);
        assert_eq!(server.retained_script_fingerprints, 1);
        assert_retained_counts(&server);
        let snapshots = drain_snapshot_batches(&bridge);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].0, healthy);
        assert_eq!(snapshots[0].1.scripts().len(), 1);
    }

    #[test]
    fn global_backpressure_preserves_earlier_terminal_failure_and_journal() {
        let mut fixture = fixture();
        let offender = ConnectionId(7);
        let healthy = ConnectionId(8);
        let filler_peers = (0..MAX_REPLICATION_BRIDGE_BATCHES
            / MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER)
            .map(|offset| ConnectionId(100 + offset as u64))
            .collect::<Vec<_>>();
        let mut all_peers = vec![offender, healthy];
        all_peers.extend(filler_peers.iter().copied());
        let bridge = bridge_with(&all_peers);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[offender, healthy],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
        let offender_baseline = server.peers.get_mut(&offender).unwrap();
        offender_baseline.next_sequence = None;
        offender_baseline.last_retained_sequence = NonZeroU64::new(u64::MAX);
        set_health(&mut fixture, 444);
        let owner = script_owner(&fixture, fixture.entity);
        let mutations = ScriptMutationBatch {
            full_resync_required: false,
            owner_resyncs: Vec::new(),
            fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
        };
        fill_bridge_to_one_free_batch(&bridge, &filler_peers);
        let last_filler = *filler_peers.last().unwrap();
        bridge.enqueue_outbound(last_filler, vec![0]).unwrap();

        let emission = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[offender, healthy],
                &bridge,
                &mutations,
            )
            .unwrap();

        assert_eq!(
            emission.global_backpressure(),
            Some(&ReplicationBridgeError::QueueCapacity)
        );
        assert!(!emission.journal_covered());
        assert_eq!(emission.terminal_failures().len(), 1);
        assert_eq!(emission.terminal_failures()[0].peer(), offender);
        assert_eq!(
            emission.terminal_failures()[0].error(),
            &EcsIrServerError::SequenceExhausted
        );
        assert!(!server.peers.contains_key(&offender));
        assert!(server.peers.contains_key(&healthy));
        assert_retained_counts(&server);
    }

    #[test]
    fn zero_ready_reconciliation_releases_only_the_ecs_ir_registry_domain() {
        let mut fixture = fixture();
        let bridge = bridge_with(&[]);
        let mut server = EcsIrServerReplication::new();
        fixture
            .world
            .resource_mut::<NetworkEntityRegistry>()
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [fixture.entity])
            .unwrap();
        let stable_id = fixture
            .world
            .resource::<NetworkEntityRegistry>()
            .id_for(fixture.entity)
            .unwrap();

        let initial = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(initial.journal_covered());
        assert!(fixture
            .world
            .resource::<NetworkEntityRegistry>()
            .domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity));

        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        let released = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(released.journal_covered());
        let registry = fixture.world.resource::<NetworkEntityRegistry>();
        assert_eq!(registry.id_for(fixture.entity), Some(stable_id));
        assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, fixture.entity));
        assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity));
    }

    #[test]
    fn registry_replacement_is_fail_closed_until_active_peer_state_is_removed() {
        let mut fixture = fixture();
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        let mut server = EcsIrServerReplication::new();
        server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        take_message(&bridge);
        let first_instance = fixture.world.resource::<NetworkEntityRegistry>().instance();
        fixture.world.insert_resource(NetworkEntityRegistry::new());
        let replacement_instance = fixture.world.resource::<NetworkEntityRegistry>().instance();
        assert_ne!(first_instance, replacement_instance);

        assert_eq!(
            server.emit(
                &mut fixture.world,
                &fixture.catalog,
                &[peer],
                &bridge,
                &ScriptMutationBatch::default(),
            ),
            Err(EcsIrServerError::RegistryInstanceChanged {
                previous: first_instance,
                current: replacement_instance,
            })
        );

        assert!(bridge.disconnect_peer(peer));
        assert!(server.remove_peer(peer));
        let reconciled = server
            .emit(
                &mut fixture.world,
                &fixture.catalog,
                &[],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert!(reconciled.journal_covered());
        assert_eq!(server.registry_instance, Some(replacement_instance));
    }

    #[test]
    fn chunking_preserves_reliable_sequence_and_partial_backpressure_baseline() {
        let peer = ConnectionId(7);
        let bridge = bridge_with(&[peer]);
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER - 1 {
            bridge.enqueue_outbound(peer, vec![1]).unwrap();
        }
        let count = MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1;
        let (mut baseline, keys) = removal_baseline(count);
        let mut pending = PendingChunk::new();
        let mut report = PeerEmission {
            chunks: 0,
            bytes: 0,
        };
        for key in keys {
            push_change(
                Change::Remove(key),
                peer,
                &mut baseline,
                &mut pending,
                &bridge,
                &mut report,
            )
            .unwrap();
        }
        assert_eq!(report.chunks, 1);
        assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(1));
        assert_eq!(baseline.script_fingerprints.len(), 1);
        assert_eq!(
            flush_chunk(peer, &mut baseline, &mut pending, &bridge, &mut report),
            Err(EcsIrServerError::PeerBridge {
                peer,
                source: ReplicationBridgeError::PeerQueueCapacity,
            })
        );
        assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(1));
        assert_eq!(baseline.script_fingerprints.len(), 1);

        let continuation = bridge_with(&[peer]);
        let remaining = *baseline.script_fingerprints.keys().next().unwrap();
        let mut pending = PendingChunk::new();
        push_change(
            Change::Remove(remaining),
            peer,
            &mut baseline,
            &mut pending,
            &continuation,
            &mut report,
        )
        .unwrap();
        flush_chunk(
            peer,
            &mut baseline,
            &mut pending,
            &continuation,
            &mut report,
        )
        .unwrap();
        assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(2));
        assert!(baseline.script_fingerprints.is_empty());
        let (_, EcsIrMessage::Snapshot(batch)) = take_message(&continuation) else {
            panic!("expected continuation")
        };
        assert_eq!(batch.sequence(), NonZeroU64::new(2).unwrap());
    }

    #[test]
    fn one_chunk_never_crosses_the_application_byte_ceiling() {
        let key = EcsIrScriptKey::new(NetworkEntityId::new(1).unwrap(), 1).unwrap();
        let bytes = vec![0; MAX_APPLICATION_PAYLOAD_BYTES / 2];
        let fingerprint = ScriptSnapshotFingerprint::from_encoded(&bytes);
        let mut pending = PendingChunk::new();
        let first = Change::Script(key, fingerprint, bytes.clone());
        assert!(pending.can_push(&first));
        pending.push(first);
        assert!(!pending.can_push(&Change::Script(key, fingerprint, bytes)));
        assert!(pending.encoded_bytes <= MAX_APPLICATION_PAYLOAD_BYTES);
    }
}
