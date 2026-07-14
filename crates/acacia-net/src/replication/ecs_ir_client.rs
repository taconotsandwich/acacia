use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    DynamicFieldDefault, FieldBlobEntry, FieldMapResource, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::managed_dispatch::{
    dispatch_controls, dispatch_reference_retirements, has_managed_dispatch_callback,
    ActiveManagedDispatchSerial, DispatchControlBatch,
};
use acacia_scripting_core::reference_table::{
    CollectedReference, ReferencePayload, ReferenceTableError, ScriptReferenceTable,
};
use acacia_scripting_core::script_packet::{OwnerKey, RetirementIdentity};
use acacia_scripting_core::script_teardown::{
    fire_entity_reference_teardown, fire_entity_script_teardown, fire_script_teardown,
    with_script_entity_retiring, ScriptTeardownObserverInstalled,
};
use acacia_scripting_core::{
    advance_script_storage_mutation_publication, begin_script_storage_mutation_publication,
    DynamicFieldValue, DynamicScriptFields, GCHandle, ManagedScriptEntry, ManagedScriptStore,
    PendingScriptFieldOrigin, PendingScriptFields, ScriptDispatchScope, ScriptSlot,
    ScriptStorageMutation, ScriptStorageMutationPublication, ScriptTypeId, ScriptTypeMap,
};
use thiserror::Error;

use crate::core::net::ConnectionId;

use super::ecs_ir_wire::{EcsIrAck, EcsIrScriptKey, EcsIrSnapshotBatch};
use super::entity::{
    InboundEntityDomain, InboundEntityLeaseState, NetworkEntityError, NetworkEntityId,
    NetworkEntityMappings, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS,
};
use super::schema::{ScriptSchemaDigest, MAX_SCRIPT_SCHEMA_ROWS};
use super::script::{
    decode_script_snapshot, prepare_script_snapshot, PreparedScriptApply,
    PreparedScriptStorageApply, ScriptReplicationCatalog, ScriptReplicationError,
};
use super::script_reference::{
    resolve_script_reference_fields_in_transaction, NetworkReferenceApplyContext,
    NetworkReferenceMap, ScriptReferenceCompositionError, MAX_NETWORK_REFERENCES_PER_ENTITY,
};

pub const MAX_ECS_IR_CLIENT_NETWORK_REFERENCES: usize = MAX_NETWORK_REFERENCES_PER_ENTITY * 16;
pub const MAX_ECS_IR_CLIENT_OWNED_SCRIPTS: usize = 262_144;

#[derive(Default)]
pub struct EcsIrClientReplication {
    last_applied: HashMap<ConnectionId, NonZeroU64>,
    known_peers: HashSet<ConnectionId>,
    reference_mappings: HashMap<ConnectionId, BTreeMap<NetworkEntityId, NetworkReferenceMap>>,
    reference_mapping_count: usize,
    script_ownership: HashMap<ConnectionId, BTreeMap<NetworkEntityId, ScriptOwnership>>,
    owned_script_count: usize,
    schema: Option<CompiledClientSchema>,
}

impl EcsIrClientReplication {
    pub fn apply_snapshot(
        &mut self,
        world: &mut World,
        peer: ConnectionId,
        catalog: &ScriptReplicationCatalog,
        batch: &EcsIrSnapshotBatch,
    ) -> Result<EcsIrAck, EcsIrClientApplyError> {
        reject_managed_dispatch_reentry(world)?;
        self.validate_sequence(peer, batch.sequence())?;
        self.validate_reference_accounting()?;
        self.validate_ownership_accounting()?;
        if !self.known_peers.contains(&peer) && self.known_peers.len() >= MAX_NETWORK_ENTITY_PEERS {
            return Err(EcsIrClientApplyError::PeerLimit {
                limit: MAX_NETWORK_ENTITY_PEERS,
            });
        }
        let schema_key = client_schema_key(world, catalog)?;
        let schema_candidate = if self
            .schema
            .as_ref()
            .is_none_or(|schema| schema.key != schema_key)
        {
            let metadata = snapshot_metadata(world, catalog)?;
            let requirements = CompiledRequirementPlan::compile(&metadata)?;
            Some(CompiledClientSchema {
                key: schema_key,
                metadata,
                requirements,
            })
        } else {
            None
        };
        let schema = schema_candidate
            .as_ref()
            .or(self.schema.as_ref())
            .expect("compiled client schema was installed");
        let plan = prepare_batch(
            world,
            peer,
            catalog,
            &schema.metadata,
            &schema.requirements,
            batch,
            ClientReplicationState {
                references: ClientReferenceMappingState {
                    peer: self.reference_mappings.get(&peer),
                    total: self.reference_mapping_count,
                },
                ownership: ClientOwnershipState {
                    peer: self.script_ownership.get(&peer),
                    total: self.owned_script_count,
                },
            },
        )?;
        preflight_commit_batch(world, peer, &plan)?;
        let storage_publication = prepare_storage_publication(world, [(peer, &plan)])?;
        let sequence = batch.sequence();
        run_once_in_dispatch_scope(world, move |world| {
            world.defer_component_hooks(move |world| {
                let mut plan = plan;
                preflight_commit_batch(world, peer, &plan)?;
                let storage_token = storage_publication.begin(world)?;
                let committed = plan.take_client_commit();
                self.publish_commit(peer, committed);
                if let Some(schema) = schema_candidate {
                    self.schema = Some(schema);
                }
                self.known_peers.insert(peer);
                self.last_applied.insert(peer, sequence);
                commit_batch(world, peer, plan);
                storage_publication.finish(world, storage_token);
                Ok(EcsIrAck::new(sequence))
            })
        })
    }

    fn publish_commit(&mut self, peer: ConnectionId, committed: ClientCommit) {
        if !committed.reference_mapping_updates.is_empty() {
            let peer_mappings = self.reference_mappings.entry(peer).or_default();
            for (network_id, mappings) in committed.reference_mapping_updates {
                if let Some(mappings) = mappings {
                    peer_mappings.insert(network_id, mappings);
                } else {
                    peer_mappings.remove(&network_id);
                }
            }
        }
        if self
            .reference_mappings
            .get(&peer)
            .is_some_and(BTreeMap::is_empty)
        {
            self.reference_mappings.remove(&peer);
        }
        self.reference_mapping_count = committed.reference_mapping_count;
        if !committed.ownership_updates.is_empty() {
            let peer_ownership = self.script_ownership.entry(peer).or_default();
            for (network_id, ownership) in committed.ownership_updates {
                if let Some(ownership) = ownership {
                    peer_ownership.insert(network_id, ownership);
                } else {
                    peer_ownership.remove(&network_id);
                }
            }
        }
        if self
            .script_ownership
            .get(&peer)
            .is_some_and(BTreeMap::is_empty)
        {
            self.script_ownership.remove(&peer);
        }
        self.owned_script_count = committed.owned_script_count;
    }

    pub fn clear_peer(
        &mut self,
        world: &mut World,
        peer: ConnectionId,
    ) -> Result<usize, EcsIrClientApplyError> {
        reject_managed_dispatch_reentry(world)?;
        self.validate_reference_accounting()?;
        self.validate_ownership_accounting()?;
        let plan = prepare_peer_cleanup(
            world,
            peer,
            self.schema.as_ref(),
            ClientReferenceMappingState {
                peer: self.reference_mappings.get(&peer),
                total: self.reference_mapping_count,
            },
            ClientOwnershipState {
                peer: self.script_ownership.get(&peer),
                total: self.owned_script_count,
            },
        )?;
        let count = plan.despawns.len();
        preflight_commit_batch(world, peer, &plan)?;
        let storage_publication = prepare_storage_publication(world, [(peer, &plan)])?;
        run_once_in_dispatch_scope(world, move |world| {
            world.defer_component_hooks(move |world| {
                let mut plan = plan;
                preflight_commit_batch(world, peer, &plan)?;
                let storage_token = storage_publication.begin(world)?;
                let committed = plan.take_client_commit();
                self.publish_commit(peer, committed);
                self.last_applied.remove(&peer);
                self.known_peers.remove(&peer);
                commit_batch(world, peer, plan);
                storage_publication.finish(world, storage_token);
                Ok(count)
            })
        })
    }

    pub fn reset(&mut self, world: &mut World) -> Result<usize, EcsIrClientApplyError> {
        reject_managed_dispatch_reentry(world)?;
        self.validate_reference_accounting()?;
        self.validate_ownership_accounting()?;
        let mappings = world
            .get_resource::<NetworkEntityMappings>()
            .ok_or(EcsIrClientApplyError::MissingMappings)?;
        let mut peers = self.known_peers.clone();
        peers.extend(mappings.peers());
        peers.extend(self.reference_mappings.keys().copied());
        peers.extend(self.script_ownership.keys().copied());
        let mut peers = peers.into_iter().collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        let mut unique = HashSet::new();
        for peer in &peers {
            for (_network_id, entity) in mappings.inbound_pairs(*peer, InboundEntityDomain::EcsIr) {
                if !unique.insert(entity) {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "one replica entity is mapped by multiple peers",
                    ));
                }
            }
        }
        let mut plans = Vec::with_capacity(peers.len());
        let mut reference_mapping_count = self.reference_mapping_count;
        let mut owned_script_count = self.owned_script_count;
        let mut count = 0usize;
        for peer in peers {
            let plan = prepare_peer_cleanup(
                world,
                peer,
                self.schema.as_ref(),
                ClientReferenceMappingState {
                    peer: self.reference_mappings.get(&peer),
                    total: reference_mapping_count,
                },
                ClientOwnershipState {
                    peer: self.script_ownership.get(&peer),
                    total: owned_script_count,
                },
            )?;
            reference_mapping_count = plan.reference_mapping_count;
            owned_script_count = plan.owned_script_count;
            count = count.checked_add(plan.despawns.len()).ok_or(
                EcsIrClientApplyError::CommitInvariant("client reset entity count overflowed"),
            )?;
            preflight_commit_batch(world, peer, &plan)?;
            plans.push((peer, plan));
        }
        if reference_mapping_count != 0 || owned_script_count != 0 {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "client reset retained ECS IR accounting",
            ));
        }
        let storage_publication =
            prepare_storage_publication(world, plans.iter().map(|(peer, plan)| (*peer, plan)))?;
        run_once_in_dispatch_scope(world, move |world| {
            world.defer_component_hooks(move |world| {
                for (peer, plan) in &plans {
                    preflight_commit_batch(world, *peer, plan)?;
                }
                let storage_token = storage_publication.begin(world)?;
                self.last_applied.clear();
                self.known_peers.clear();
                self.reference_mapping_count = 0;
                self.reference_mappings.clear();
                self.owned_script_count = 0;
                self.script_ownership.clear();
                for (peer, plan) in plans {
                    commit_batch(world, peer, plan);
                }
                storage_publication.finish(world, storage_token);
                Ok(())
            })
        })?;
        Ok(count)
    }

    pub fn last_applied(&self, peer: ConnectionId) -> Option<NonZeroU64> {
        self.last_applied.get(&peer).copied()
    }

    fn validate_sequence(
        &self,
        peer: ConnectionId,
        actual: NonZeroU64,
    ) -> Result<(), EcsIrClientApplyError> {
        let previous = self.last_applied.get(&peer).copied();
        let expected = match previous {
            Some(previous) => previous
                .get()
                .checked_add(1)
                .and_then(NonZeroU64::new)
                .ok_or(EcsIrClientApplyError::SequenceExhausted { peer })?,
            None => NonZeroU64::MIN,
        };
        if previous.is_some_and(|previous| actual <= previous) {
            return Err(EcsIrClientApplyError::SequenceReplay {
                peer,
                previous: previous.expect("checked as present"),
                actual,
            });
        }
        if actual != expected {
            return Err(EcsIrClientApplyError::SequenceGap {
                peer,
                expected,
                actual,
            });
        }
        Ok(())
    }

    fn validate_ownership_accounting(&self) -> Result<(), EcsIrClientApplyError> {
        for ownership in self.script_ownership.values() {
            for (network_id, ownership) in ownership {
                ownership.validate(*network_id)?;
            }
        }
        let actual = self
            .script_ownership
            .values()
            .flat_map(BTreeMap::values)
            .map(ScriptOwnership::len)
            .try_fold(0usize, usize::checked_add)
            .ok_or(EcsIrClientApplyError::CommitInvariant(
                "client script ownership count overflowed",
            ))?;
        if actual != self.owned_script_count {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "client script ownership count diverged",
            ));
        }
        if actual > MAX_ECS_IR_CLIENT_OWNED_SCRIPTS {
            return Err(EcsIrClientApplyError::OwnedScriptLimit {
                limit: MAX_ECS_IR_CLIENT_OWNED_SCRIPTS,
                actual,
            });
        }
        Ok(())
    }

    fn validate_reference_accounting(&self) -> Result<(), EcsIrClientApplyError> {
        let actual = self
            .reference_mappings
            .values()
            .flat_map(BTreeMap::values)
            .map(NetworkReferenceMap::len)
            .try_fold(0usize, usize::checked_add)
            .ok_or(EcsIrClientApplyError::CommitInvariant(
                "client reference mapping count overflowed",
            ))?;
        if actual != self.reference_mapping_count {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "client reference mapping count diverged",
            ));
        }
        if actual > MAX_ECS_IR_CLIENT_NETWORK_REFERENCES {
            return Err(EcsIrClientApplyError::ReferenceMappingLimit {
                limit: MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
                actual,
            });
        }
        Ok(())
    }
}

impl Resource for EcsIrClientReplication {}

#[derive(Debug, Error)]
pub enum EcsIrClientApplyError {
    #[error("ECS IR sequence from peer {peer:?} replayed {actual} after {previous}")]
    SequenceReplay {
        peer: ConnectionId,
        previous: NonZeroU64,
        actual: NonZeroU64,
    },
    #[error("ECS IR sequence from peer {peer:?} has a gap: expected {expected}, got {actual}")]
    SequenceGap {
        peer: ConnectionId,
        expected: NonZeroU64,
        actual: NonZeroU64,
    },
    #[error("ECS IR sequence space for peer {peer:?} is exhausted")]
    SequenceExhausted { peer: ConnectionId },
    #[error("ECS IR client peer count exceeds the limit {limit}")]
    PeerLimit { limit: usize },
    #[error("ECS IR client network-reference entity count exceeds the per-peer limit {limit}")]
    ReferenceEntityLimit { limit: usize },
    #[error(
        "ECS IR client network-reference mappings would use {actual}, exceeding the aggregate limit {limit}"
    )]
    ReferenceMappingLimit { limit: usize, actual: usize },
    #[error("the installed script dispatch scope rejected the ECS IR operation")]
    DispatchScopeRejected,
    #[error("the installed script dispatch scope did not invoke the ECS IR operation")]
    DispatchScopeInvocation,
    #[error("ECS IR client managed mutation requires ScriptDispatchScope")]
    MissingDispatchScope,
    #[error("ECS IR client mutation cannot reenter active managed dispatch {serial}")]
    ManagedDispatchReentry { serial: u64 },
    #[error("ECS IR client requires NetworkEntityMappings")]
    MissingMappings,
    #[error("ECS IR client requires ScriptTypeMap")]
    MissingScriptTypes,
    #[error("ECS IR client requires FieldMapResource")]
    MissingFieldMap,
    #[error("ECS IR client requires ManagedScriptStore")]
    MissingManagedScriptStore,
    #[error("ECS IR client has active script ownership but no compiled cleanup schema")]
    MissingCleanupSchema,
    #[error(
        "ECS IR cleanup schema changed after ownership was recorded: registration {compiled_registration}->{active_registration}, field map {compiled_field_map}->{active_field_map}"
    )]
    CleanupSchemaChanged {
        compiled_registration: u64,
        active_registration: u64,
        compiled_field_map: u64,
        active_field_map: u64,
    },
    #[error(
        "script registration changed after catalog discovery: catalog {catalog}, active {active}"
    )]
    RegistrationRevisionMismatch { catalog: u64, active: u64 },
    #[error("script snapshots are not strictly sorted at index {index}")]
    NonCanonicalScriptOrder { index: usize },
    #[error(
        "script {script_type_id:#018x} on network entity {entity:?} is both updated and removed"
    )]
    ConflictingScriptMutation {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("network entity {0:?} is not mapped and is not spawned by this batch")]
    UnknownNetworkEntity(NetworkEntityId),
    #[error("network entity {0:?} is already mapped and cannot be spawned again")]
    DuplicateSpawn(NetworkEntityId),
    #[error("network entity {0:?} is reserved and cannot receive state without hydration")]
    UnhydratedReservedEntity(NetworkEntityId),
    #[error("network entity {network_id:?} resolves to dead local entity {entity:?}")]
    DeadMappedEntity {
        network_id: NetworkEntityId,
        entity: Entity,
    },
    #[error("network entity {0:?} carries script state while being despawned")]
    StateForDespawn(NetworkEntityId),
    #[error(
        "network script {script_type_id:#018x} collides with local script state on entity {entity:?}"
    )]
    LocalScriptCollision {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error(
        "script {script_type_id:#018x} on network entity {entity:?} is not directly owned by ECS IR"
    )]
    UnownedScriptRemoval {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("network entity {0:?} has no ECS IR script ownership state")]
    MissingScriptOwnership(NetworkEntityId),
    #[error(
        "ECS IR client owned-script count would use {actual}, exceeding the aggregate limit {limit}"
    )]
    OwnedScriptLimit { limit: usize, actual: usize },
    #[error(
        "network entity {entity:?} owns {actual} scripts, exceeding the per-entity limit {limit}"
    )]
    EntityOwnedScriptLimit {
        entity: NetworkEntityId,
        limit: usize,
        actual: usize,
    },
    #[error("script {script_type_id:#018x} has conflicting non-network pending storage")]
    PendingStorageConflict { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no committed runtime metadata")]
    MissingScriptMetadata { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no field-map metadata")]
    MissingScriptFieldMap { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no valid packet layout metadata")]
    MissingScriptPacketLayout { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has inconsistent fixed storage metadata")]
    FixedStorageMetadata { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} is missing fixed storage on {entity:?}")]
    MissingFixedStorage {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("script type {script_type_id:#018x} dynamic field {field_name:?} has no default")]
    MissingDynamicDefault {
        script_type_id: u64,
        field_name: String,
    },
    #[error("script {script_type_id:#018x} requires unknown script {required_type_id:#018x}")]
    UnknownRequiredScript {
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error("required script graph contains a cycle at {script_type_id:#018x}")]
    RequiredScriptCycle { script_type_id: u64 },
    #[error(
        "script {script_type_id:#018x} requires missing script {required_type_id:#018x} after this batch"
    )]
    MissingRequiredScript {
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error("script reference storage is missing for entity {0:?}")]
    MissingReferenceTable(NetworkEntityId),
    #[error("script reference retirement requires a managed dispatcher")]
    MissingRetirementDispatcher,
    #[error("script storage epoch is exhausted")]
    StorageEpochExhausted,
    #[error("ECS IR commit invariant failed: {0}")]
    CommitInvariant(&'static str),
    #[error("required scripting storage component {0} is not registered")]
    MissingStorageComponent(&'static str),
    #[error(transparent)]
    NetworkEntity(#[from] NetworkEntityError),
    #[error(transparent)]
    Script(#[from] ScriptReplicationError),
    #[error(transparent)]
    ScriptReference(#[from] ScriptReferenceCompositionError),
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
}

struct MetadataSnapshot {
    scripts: BTreeMap<u64, ScriptMetadata>,
    reference_schema: std::sync::Arc<acacia_scripting_core::ReferenceSchema>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct ClientSchemaKey {
    registration_revision: u64,
    schema_digest: ScriptSchemaDigest,
    field_map_instance_id: u64,
}

struct CompiledClientSchema {
    key: ClientSchemaKey,
    metadata: MetadataSnapshot,
    requirements: CompiledRequirementPlan,
}

struct CompiledRequirementPlan {
    requirements: BTreeMap<u64, Vec<u64>>,
    topological_rank: BTreeMap<u64, usize>,
}

impl CompiledRequirementPlan {
    fn compile(metadata: &MetadataSnapshot) -> Result<Self, EcsIrClientApplyError> {
        let mut requirements = BTreeMap::new();
        let mut dependents = BTreeMap::<u64, Vec<u64>>::new();
        let mut indegree = BTreeMap::<u64, usize>::new();
        for script_type_id in metadata.scripts.keys() {
            dependents.insert(*script_type_id, Vec::new());
            indegree.insert(*script_type_id, 0);
        }
        for (script_type_id, script) in &metadata.scripts {
            let required = script
                .required
                .iter()
                .map(|required| required.0)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            for required_type_id in &required {
                if !metadata.scripts.contains_key(required_type_id) {
                    return Err(EcsIrClientApplyError::UnknownRequiredScript {
                        script_type_id: *script_type_id,
                        required_type_id: *required_type_id,
                    });
                }
                dependents
                    .get_mut(required_type_id)
                    .expect("validated required script exists")
                    .push(*script_type_id);
            }
            indegree.insert(*script_type_id, required.len());
            requirements.insert(*script_type_id, required);
        }
        for values in dependents.values_mut() {
            values.sort_unstable();
        }
        let mut ready = indegree
            .iter()
            .filter_map(|(script_type_id, degree)| (*degree == 0).then_some(*script_type_id))
            .collect::<BTreeSet<_>>();
        let mut topological_rank = BTreeMap::new();
        while let Some(script_type_id) = ready.pop_first() {
            let rank = topological_rank.len();
            topological_rank.insert(script_type_id, rank);
            for dependent in &dependents[&script_type_id] {
                let degree = indegree
                    .get_mut(dependent)
                    .expect("compiled dependent exists");
                *degree -= 1;
                if *degree == 0 {
                    ready.insert(*dependent);
                }
            }
        }
        if topological_rank.len() != metadata.scripts.len() {
            let script_type_id = indegree
                .into_iter()
                .find_map(|(script_type_id, degree)| (degree != 0).then_some(script_type_id))
                .expect("a short topological order has a cyclic node");
            return Err(EcsIrClientApplyError::RequiredScriptCycle { script_type_id });
        }
        Ok(Self {
            requirements,
            topological_rank,
        })
    }

    fn closure(
        &self,
        seeds: impl IntoIterator<Item = u64>,
    ) -> Result<BTreeSet<u64>, EcsIrClientApplyError> {
        let mut closure = BTreeSet::new();
        let mut pending = seeds.into_iter().collect::<Vec<_>>();
        while let Some(script_type_id) = pending.pop() {
            if !closure.insert(script_type_id) {
                continue;
            }
            let required = self
                .requirements
                .get(&script_type_id)
                .ok_or(EcsIrClientApplyError::MissingScriptMetadata { script_type_id })?;
            pending.extend(required.iter().copied());
        }
        Ok(closure)
    }

    fn validate_closure(&self, post_scripts: &BTreeSet<u64>) -> Result<(), EcsIrClientApplyError> {
        for script_type_id in post_scripts {
            let required = self.requirements.get(script_type_id).ok_or(
                EcsIrClientApplyError::MissingScriptMetadata {
                    script_type_id: *script_type_id,
                },
            )?;
            if let Some(required_type_id) = required
                .iter()
                .find(|required| !post_scripts.contains(required))
            {
                return Err(EcsIrClientApplyError::MissingRequiredScript {
                    script_type_id: *script_type_id,
                    required_type_id: *required_type_id,
                });
            }
        }
        Ok(())
    }

    fn order_removals(&self, removals: &mut [RemovalPlan]) {
        removals.sort_unstable_by_key(|removal| {
            std::cmp::Reverse(self.topological_rank[&removal.script_type_id])
        });
    }
}

#[derive(Clone)]
struct ScriptMetadata {
    type_name: String,
    packet_layout_id: u64,
    blob_size: usize,
    callback_mask: acacia_scripting_core::CallbackMask,
    required: Vec<ScriptTypeId>,
    field_map: FieldBlobEntry,
}

struct PreparedIncoming {
    key: EcsIrScriptKey,
    apply: PreparedScriptApply,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ScriptOwnership {
    direct: BTreeSet<u64>,
    automatic: BTreeSet<u64>,
}

impl ScriptOwnership {
    fn len(&self) -> usize {
        self.direct.len() + self.automatic.len()
    }

    fn is_empty(&self) -> bool {
        self.direct.is_empty() && self.automatic.is_empty()
    }

    fn contains(&self, script_type_id: u64) -> bool {
        self.direct.contains(&script_type_id) || self.automatic.contains(&script_type_id)
    }

    fn all(&self) -> impl Iterator<Item = u64> + '_ {
        self.direct.iter().chain(&self.automatic).copied()
    }

    fn validate(&self, entity: NetworkEntityId) -> Result<(), EcsIrClientApplyError> {
        if self
            .direct
            .iter()
            .any(|script_type_id| self.automatic.contains(script_type_id))
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "direct and automatic script ownership overlap",
            ));
        }
        let actual = self.len();
        if actual > MAX_SCRIPT_SCHEMA_ROWS {
            return Err(EcsIrClientApplyError::EntityOwnedScriptLimit {
                entity,
                limit: MAX_SCRIPT_SCHEMA_ROWS,
                actual,
            });
        }
        Ok(())
    }
}

struct BatchPlan {
    spawns: Vec<SpawnPlan>,
    despawns: Vec<DespawnPlan>,
    entities: Vec<EntityPlan>,
    has_retirements: bool,
    reference_mapping_updates: Vec<ReferenceMappingUpdate>,
    reference_mapping_count: usize,
    ownership_updates: Vec<OwnershipUpdate>,
    owned_script_count: usize,
}

impl BatchPlan {
    fn take_client_commit(&mut self) -> ClientCommit {
        ClientCommit {
            reference_mapping_updates: std::mem::take(&mut self.reference_mapping_updates),
            reference_mapping_count: self.reference_mapping_count,
            ownership_updates: std::mem::take(&mut self.ownership_updates),
            owned_script_count: self.owned_script_count,
        }
    }
}

type ReferenceMappingUpdate = (NetworkEntityId, Option<NetworkReferenceMap>);
type OwnershipUpdate = (NetworkEntityId, Option<ScriptOwnership>);

struct ClientCommit {
    reference_mapping_updates: Vec<ReferenceMappingUpdate>,
    reference_mapping_count: usize,
    ownership_updates: Vec<OwnershipUpdate>,
    owned_script_count: usize,
}

struct ClientReferenceMappingState<'a> {
    peer: Option<&'a BTreeMap<NetworkEntityId, NetworkReferenceMap>>,
    total: usize,
}

struct ClientOwnershipState<'a> {
    peer: Option<&'a BTreeMap<NetworkEntityId, ScriptOwnership>>,
    total: usize,
}

struct ClientReplicationState<'a> {
    references: ClientReferenceMappingState<'a>,
    ownership: ClientOwnershipState<'a>,
}

struct SpawnPlan {
    network_id: NetworkEntityId,
    lease: SpawnLeasePlan,
}

struct DespawnPlan {
    network_id: NetworkEntityId,
    entity: Entity,
    lease_state: InboundEntityLeaseState,
    physical_removed: bool,
    cleanup: Option<EntityPlan>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpawnLeasePlan {
    Reserved(Entity),
    ExistingPhysical(Entity),
    NewPhysical,
}

enum EntityTarget {
    Existing(Entity),
    Spawn {
        network_id: NetworkEntityId,
        existing: Option<Entity>,
    },
}

struct EntityPlan {
    network_id: NetworkEntityId,
    target: EntityTarget,
    storage_writes: Vec<ScriptStorageWrite>,
    dynamic: DynamicScriptFields,
    dynamic_changed: bool,
    pending: PendingScriptFields,
    pending_changed: bool,
    removals: Vec<RemovalPlan>,
    references: Option<ReferencePlan>,
    touched_scripts: Vec<TouchedScript>,
}

struct EntityMutationInput {
    incoming: Vec<PreparedIncoming>,
    removals: Vec<EcsIrScriptKey>,
    current_network_references: NetworkReferenceMap,
    current_ownership: ScriptOwnership,
    release_all: bool,
    physical_despawn: bool,
}

#[derive(Clone, Copy)]
struct TouchedScript {
    script_type_id: u64,
    packet_layout_id: u64,
    attachment_identity: Option<u64>,
    removed: bool,
}

struct ScriptOwnerResyncPlan {
    peer: ConnectionId,
    network_id: NetworkEntityId,
    entity: Option<Entity>,
    script: TouchedScript,
}

struct StoragePublicationPlan {
    changed: bool,
    store_topology_revision: u64,
    owner_resyncs: Vec<ScriptOwnerResyncPlan>,
}

impl StoragePublicationPlan {
    fn begin(
        &self,
        world: &mut World,
    ) -> Result<Option<ScriptStorageMutationPublication>, EcsIrClientApplyError> {
        let topology_revision = world
            .get_resource::<ManagedScriptStore>()
            .ok_or(EcsIrClientApplyError::MissingManagedScriptStore)?
            .topology_revision();
        if topology_revision != self.store_topology_revision {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "managed script topology changed after preparation",
            ));
        }
        let publication = begin_script_storage_mutation_publication(world, self.changed)
            .map_err(|_| EcsIrClientApplyError::StorageEpochExhausted)?;
        if let Some(publication) = publication.as_ref() {
            let mutations = self.resolved_mutations(world, false);
            publication.invalidate(world, &mutations);
        }
        Ok(publication)
    }

    fn finish(self, world: &mut World, publication: Option<ScriptStorageMutationPublication>) {
        match publication {
            Some(publication) => {
                advance_script_storage_mutation_publication(world)
                    .expect("script storage epoch exhausted after ECS IR commit");
                let mutations = self.resolved_mutations(world, true);
                publication.invalidate(world, &mutations);
                publication.finish(world, &mutations);
            }
            None => assert!(
                !self.changed,
                "changed storage plan has no active publication"
            ),
        }
    }

    fn resolved_mutations(&self, world: &World, require_all: bool) -> Vec<ScriptStorageMutation> {
        let mut seen = HashSet::new();
        self.owner_resyncs
            .iter()
            .filter_map(|owner| {
                let attachment_identity = owner.script.attachment_identity?;
                let entity = owner.entity.or_else(|| {
                    require_all.then(|| {
                        world
                            .resource::<NetworkEntityMappings>()
                            .resolve_inbound(owner.peer, owner.network_id)
                            .expect("committed owner mapping lookup must remain valid")
                            .expect("committed owner mapping must exist")
                    })
                })?;
                let owner_key = OwnerKey::script(
                    entity_bits(entity),
                    owner.script.script_type_id,
                    owner.script.packet_layout_id,
                    attachment_identity,
                )
                .expect("preflighted script owner identity must remain valid");
                let mutation = if owner.script.removed {
                    ScriptStorageMutation::removed(owner_key)
                } else {
                    ScriptStorageMutation::updated(owner_key)
                };
                seen.insert(mutation).then_some(mutation)
            })
            .collect()
    }
}

fn prepare_storage_publication<'a>(
    world: &World,
    plans: impl IntoIterator<Item = (ConnectionId, &'a BatchPlan)>,
) -> Result<StoragePublicationPlan, EcsIrClientApplyError> {
    let store_topology_revision = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(EcsIrClientApplyError::MissingManagedScriptStore)?
        .topology_revision();
    let mut changed = false;
    let mut owner_resyncs = Vec::new();
    for (peer, plan) in plans {
        for entity_plan in plan.entities.iter().chain(
            plan.despawns
                .iter()
                .filter(|despawn| !despawn.physical_removed)
                .filter_map(|despawn| despawn.cleanup.as_ref()),
        ) {
            changed |= entity_plan_mutates_script_storage(entity_plan);
            let entity = match &entity_plan.target {
                EntityTarget::Existing(entity) => Some(*entity),
                EntityTarget::Spawn { existing, .. } => *existing,
            };
            owner_resyncs.extend(entity_plan.touched_scripts.iter().map(|script| {
                ScriptOwnerResyncPlan {
                    peer,
                    network_id: entity_plan.network_id,
                    entity,
                    script: *script,
                }
            }));
        }
        for despawn in plan
            .despawns
            .iter()
            .filter(|despawn| despawn.physical_removed)
        {
            let scripts = active_script_storage_on_entity(world, despawn.entity)?;
            changed |= world
                .get_resource::<ScriptTeardownObserverInstalled>()
                .is_some()
                || !scripts.is_empty()
                || world
                    .get_resource::<ManagedScriptStore>()
                    .is_some_and(|store| store.scripts_for_entity(despawn.entity).next().is_some())
                || world
                    .get_component::<PendingScriptFields>(despawn.entity)
                    .is_some()
                || world
                    .get_component::<ScriptReferenceTable>(despawn.entity)
                    .is_some();
            owner_resyncs.extend(scripts.into_iter().map(|script| ScriptOwnerResyncPlan {
                peer,
                network_id: despawn.network_id,
                entity: Some(despawn.entity),
                script,
            }));
        }
    }
    if !owner_resyncs.is_empty() {
        changed = true;
    }
    for owner in &owner_resyncs {
        let Some(attachment_identity) = owner.script.attachment_identity else {
            continue;
        };
        OwnerKey::script(
            owner.entity.map_or(1, entity_bits),
            owner.script.script_type_id,
            owner.script.packet_layout_id,
            attachment_identity,
        )
        .map_err(|_| {
            EcsIrClientApplyError::CommitInvariant("script owner resync identity is invalid")
        })?;
    }
    Ok(StoragePublicationPlan {
        changed,
        store_topology_revision,
        owner_resyncs,
    })
}

fn entity_plan_mutates_script_storage(plan: &EntityPlan) -> bool {
    !plan.storage_writes.is_empty()
        || plan.dynamic_changed
        || plan.pending_changed
        || !plan.removals.is_empty()
        || plan.references.is_some()
}

fn active_script_storage_on_entity(
    world: &World,
    entity: Entity,
) -> Result<Vec<TouchedScript>, EcsIrClientApplyError> {
    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return Ok(Vec::new());
    };
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    let mut active = Vec::new();
    for (script_type_id, entry) in store.scripts_for_entity(entity) {
        let attachment_identity = entry.attachment_identity();
        if attachment_identity == 0 {
            continue;
        }
        let packet_layout_id = field_map
            .script_packet_layout_id(script_type_id.0)
            .map_err(|_| EcsIrClientApplyError::MissingScriptPacketLayout {
                script_type_id: script_type_id.0,
            })?;
        active.push(TouchedScript {
            script_type_id: script_type_id.0,
            packet_layout_id,
            attachment_identity: Some(attachment_identity),
            removed: true,
        });
    }
    Ok(active)
}

struct ScriptStorageWrite {
    script_type_id: u64,
    fixed_fields: Vec<u8>,
    insert: bool,
    callback_mask: acacia_scripting_core::CallbackMask,
}

struct RemovalPlan {
    script_type_id: u64,
}

struct ReferencePlan {
    base: Option<(acacia_scripting_core::ReferenceOwnerId, u64, u64)>,
    staged: ScriptReferenceTable,
    remove_component: bool,
    retirements: Vec<RetirementIdentity>,
}

fn project_reference_mapping_count(
    current: usize,
    deltas: impl IntoIterator<Item = (usize, usize)>,
) -> Result<usize, EcsIrClientApplyError> {
    let (released, added) = deltas
        .into_iter()
        .try_fold((0usize, 0usize), |(released, added), (previous, next)| {
            Some((released.checked_add(previous)?, added.checked_add(next)?))
        })
        .ok_or(EcsIrClientApplyError::CommitInvariant(
            "network-reference mapping count overflowed",
        ))?;
    let projected = current
        .checked_sub(released)
        .and_then(|remaining| remaining.checked_add(added))
        .ok_or(EcsIrClientApplyError::CommitInvariant(
            "network-reference mapping count diverged",
        ))?;
    if projected > MAX_ECS_IR_CLIENT_NETWORK_REFERENCES {
        return Err(EcsIrClientApplyError::ReferenceMappingLimit {
            limit: MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
            actual: projected,
        });
    }
    Ok(projected)
}

fn project_owned_script_count(
    current: usize,
    deltas: impl IntoIterator<Item = (usize, usize)>,
) -> Result<usize, EcsIrClientApplyError> {
    let (released, added) = deltas
        .into_iter()
        .try_fold((0usize, 0usize), |(released, added), (previous, next)| {
            Some((released.checked_add(previous)?, added.checked_add(next)?))
        })
        .ok_or(EcsIrClientApplyError::CommitInvariant(
            "owned-script count overflowed",
        ))?;
    let projected = current
        .checked_sub(released)
        .and_then(|remaining| remaining.checked_add(added))
        .ok_or(EcsIrClientApplyError::CommitInvariant(
            "owned-script count diverged",
        ))?;
    if projected > MAX_ECS_IR_CLIENT_OWNED_SCRIPTS {
        return Err(EcsIrClientApplyError::OwnedScriptLimit {
            limit: MAX_ECS_IR_CLIENT_OWNED_SCRIPTS,
            actual: projected,
        });
    }
    Ok(projected)
}

fn validate_cleanup_schema(
    world: &World,
    schema: &CompiledClientSchema,
) -> Result<(), EcsIrClientApplyError> {
    let active_registration = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?
        .active_revision();
    let active_field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?
        .instance_id();
    if active_registration != schema.key.registration_revision
        || active_field_map != schema.key.field_map_instance_id
    {
        return Err(EcsIrClientApplyError::CleanupSchemaChanged {
            compiled_registration: schema.key.registration_revision,
            active_registration,
            compiled_field_map: schema.key.field_map_instance_id,
            active_field_map,
        });
    }
    Ok(())
}

fn prepare_peer_cleanup(
    world: &World,
    peer: ConnectionId,
    schema: Option<&CompiledClientSchema>,
    reference_state: ClientReferenceMappingState<'_>,
    ownership_state: ClientOwnershipState<'_>,
) -> Result<BatchPlan, EcsIrClientApplyError> {
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    let pairs = mappings.inbound_pairs(peer, InboundEntityDomain::EcsIr);
    let mapped_ids = pairs
        .iter()
        .map(|(network_id, _)| *network_id)
        .collect::<BTreeSet<_>>();
    if reference_state
        .peer
        .is_some_and(|references| references.keys().any(|id| !mapped_ids.contains(id)))
    {
        return Err(EcsIrClientApplyError::CommitInvariant(
            "peer cleanup has reference state for an unmapped entity",
        ));
    }
    if ownership_state
        .peer
        .is_some_and(|ownership| ownership.keys().any(|id| !mapped_ids.contains(id)))
    {
        return Err(EcsIrClientApplyError::CommitInvariant(
            "peer cleanup has script ownership for an unmapped entity",
        ));
    }

    let mut despawns = Vec::with_capacity(pairs.len());
    let mut has_retirements = false;
    let mut active_ids = BTreeSet::new();
    for (network_id, entity) in pairs {
        ensure_alive(world, network_id, entity)?;
        let lease_state = mappings
            .inbound_state(peer, network_id, InboundEntityDomain::EcsIr)?
            .ok_or(EcsIrClientApplyError::CommitInvariant(
                "peer cleanup mapping has no ECS IR lease",
            ))?;
        let physical_removed = mappings.inbound_release_removes_physical(
            peer,
            network_id,
            InboundEntityDomain::EcsIr,
        )?;
        let cleanup = match lease_state {
            InboundEntityLeaseState::Active => {
                active_ids.insert(network_id);
                let schema = schema.ok_or(EcsIrClientApplyError::MissingCleanupSchema)?;
                validate_cleanup_schema(world, schema)?;
                let ownership = ownership_state
                    .peer
                    .and_then(|ownership| ownership.get(&network_id))
                    .cloned()
                    .ok_or(EcsIrClientApplyError::MissingScriptOwnership(network_id))?;
                ownership.validate(network_id)?;
                let (cleanup, next_ownership, _) = prepare_entity(
                    world,
                    None,
                    &schema.metadata,
                    &schema.requirements,
                    network_id,
                    EntityTarget::Existing(entity),
                    EntityMutationInput {
                        incoming: Vec::new(),
                        removals: Vec::new(),
                        current_network_references: reference_state
                            .peer
                            .and_then(|references| references.get(&network_id))
                            .cloned()
                            .unwrap_or_default(),
                        current_ownership: ownership,
                        release_all: true,
                        physical_despawn: physical_removed,
                    },
                )?;
                if !next_ownership.is_empty() {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "peer cleanup retained ECS IR script ownership",
                    ));
                }
                has_retirements |= cleanup
                    .references
                    .as_ref()
                    .is_some_and(|references| !references.retirements.is_empty());
                Some(cleanup)
            }
            InboundEntityLeaseState::Reserved => {
                if ownership_state
                    .peer
                    .is_some_and(|ownership| ownership.contains_key(&network_id))
                    || reference_state
                        .peer
                        .is_some_and(|references| references.contains_key(&network_id))
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "reserved ECS IR lease carries committed client state",
                    ));
                }
                None
            }
        };
        despawns.push(DespawnPlan {
            network_id,
            entity,
            lease_state,
            physical_removed,
            cleanup,
        });
    }
    if ownership_state
        .peer
        .is_some_and(|ownership| ownership.keys().any(|id| !active_ids.contains(id)))
    {
        return Err(EcsIrClientApplyError::CommitInvariant(
            "peer cleanup ownership does not match active ECS IR leases",
        ));
    }

    let released_references = reference_state
        .peer
        .map(|references| {
            references
                .values()
                .map(NetworkReferenceMap::len)
                .try_fold(0usize, usize::checked_add)
                .ok_or(EcsIrClientApplyError::CommitInvariant(
                    "peer cleanup reference count overflowed",
                ))
        })
        .transpose()?
        .unwrap_or(0);
    let reference_mapping_count =
        project_reference_mapping_count(reference_state.total, [(released_references, 0)])?;
    let released_owned = ownership_state
        .peer
        .map(|ownership| {
            ownership
                .values()
                .map(ScriptOwnership::len)
                .try_fold(0usize, usize::checked_add)
                .ok_or(EcsIrClientApplyError::CommitInvariant(
                    "peer cleanup owned-script count overflowed",
                ))
        })
        .transpose()?
        .unwrap_or(0);
    let owned_script_count =
        project_owned_script_count(ownership_state.total, [(released_owned, 0)])?;
    if has_retirements && !has_managed_dispatch_callback(world) {
        return Err(EcsIrClientApplyError::MissingRetirementDispatcher);
    }
    Ok(BatchPlan {
        spawns: Vec::new(),
        despawns,
        entities: Vec::new(),
        has_retirements,
        reference_mapping_updates: mapped_ids
            .iter()
            .map(|network_id| (*network_id, None))
            .collect(),
        reference_mapping_count,
        ownership_updates: mapped_ids
            .into_iter()
            .map(|network_id| (network_id, None))
            .collect(),
        owned_script_count,
    })
}

fn prepare_batch(
    world: &World,
    peer: ConnectionId,
    catalog: &ScriptReplicationCatalog,
    metadata: &MetadataSnapshot,
    requirements: &CompiledRequirementPlan,
    batch: &EcsIrSnapshotBatch,
    state: ClientReplicationState<'_>,
) -> Result<BatchPlan, EcsIrClientApplyError> {
    let ClientReplicationState {
        references: reference_state,
        ownership: ownership_state,
    } = state;
    let ClientReferenceMappingState {
        peer: current_reference_mappings,
        total: current_reference_mapping_count,
    } = reference_state;
    let ClientOwnershipState {
        peer: current_ownership,
        total: current_owned_script_count,
    } = ownership_state;
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    let spawned = batch.spawns().iter().copied().collect::<BTreeSet<_>>();
    let despawned = batch.despawns().iter().copied().collect::<BTreeSet<_>>();

    let mut incoming = Vec::with_capacity(batch.scripts().len());
    let mut previous_key = None;
    for (index, encoded) in batch.scripts().iter().enumerate() {
        let snapshot = decode_script_snapshot(encoded)?;
        let key = EcsIrScriptKey::new(snapshot.entity(), snapshot.script_type_id())
            .expect("decoded script identities are nonzero");
        if previous_key.is_some_and(|previous| previous >= key) {
            return Err(EcsIrClientApplyError::NonCanonicalScriptOrder { index });
        }
        if despawned.contains(&key.entity()) {
            return Err(EcsIrClientApplyError::StateForDespawn(key.entity()));
        }
        if batch.removed_scripts().binary_search(&key).is_ok() {
            return Err(EcsIrClientApplyError::ConflictingScriptMutation {
                entity: key.entity(),
                script_type_id: key.script_type_id(),
            });
        }
        previous_key = Some(key);
        incoming.push(PreparedIncoming {
            key,
            apply: prepare_script_snapshot(catalog, snapshot)?,
        });
    }

    let mut by_entity = BTreeMap::<NetworkEntityId, Vec<PreparedIncoming>>::new();
    for script in incoming {
        by_entity
            .entry(script.key.entity())
            .or_default()
            .push(script);
    }
    let mut removals = BTreeMap::<NetworkEntityId, Vec<EcsIrScriptKey>>::new();
    for removal in batch.removed_scripts() {
        if despawned.contains(&removal.entity()) {
            return Err(EcsIrClientApplyError::StateForDespawn(removal.entity()));
        }
        removals.entry(removal.entity()).or_default().push(*removal);
    }

    let mut despawns = Vec::with_capacity(batch.despawns().len());
    let mut reference_mapping_updates = BTreeMap::new();
    let mut ownership_updates = BTreeMap::new();
    let mut removed_physical_count = 0usize;
    let mut has_retirements = false;
    for network_id in batch.despawns() {
        let entity = mappings
            .resolve_inbound(peer, *network_id)?
            .ok_or(EcsIrClientApplyError::UnknownNetworkEntity(*network_id))?;
        match mappings.inbound_state(peer, *network_id, InboundEntityDomain::EcsIr)? {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(EcsIrClientApplyError::UnhydratedReservedEntity(*network_id));
            }
            None => return Err(EcsIrClientApplyError::UnknownNetworkEntity(*network_id)),
        }
        ensure_alive(world, *network_id, entity)?;
        let physical_removed = mappings.inbound_release_removes_physical(
            peer,
            *network_id,
            InboundEntityDomain::EcsIr,
        )?;
        removed_physical_count += usize::from(physical_removed);
        let ownership = current_ownership
            .and_then(|ownership| ownership.get(network_id))
            .cloned()
            .ok_or(EcsIrClientApplyError::MissingScriptOwnership(*network_id))?;
        ownership.validate(*network_id)?;
        let (cleanup, next_ownership, _) = prepare_entity(
            world,
            Some(catalog),
            metadata,
            requirements,
            *network_id,
            EntityTarget::Existing(entity),
            EntityMutationInput {
                incoming: Vec::new(),
                removals: Vec::new(),
                current_network_references: current_reference_mappings
                    .and_then(|mappings| mappings.get(network_id))
                    .cloned()
                    .unwrap_or_default(),
                current_ownership: ownership,
                release_all: true,
                physical_despawn: physical_removed,
            },
        )?;
        if !next_ownership.direct.is_empty() || !next_ownership.automatic.is_empty() {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "released ECS IR entity retained script ownership",
            ));
        }
        has_retirements |= cleanup
            .references
            .as_ref()
            .is_some_and(|references| !references.retirements.is_empty());
        despawns.push(DespawnPlan {
            network_id: *network_id,
            entity,
            lease_state: InboundEntityLeaseState::Active,
            physical_removed,
            cleanup: Some(cleanup),
        });
        reference_mapping_updates.insert(*network_id, None);
        ownership_updates.insert(*network_id, None);
    }
    preflight_entity_teardown(
        world,
        despawns
            .iter()
            .filter(|despawn| despawn.physical_removed)
            .map(|despawn| despawn.entity),
    )?;

    let mut spawns = Vec::with_capacity(batch.spawns().len());
    let mut new_spawn_count = 0usize;
    for network_id in batch.spawns() {
        let entity = mappings.resolve_inbound(peer, *network_id)?;
        let lease = match mappings.inbound_state(peer, *network_id, InboundEntityDomain::EcsIr)? {
            Some(InboundEntityLeaseState::Active) => {
                return Err(EcsIrClientApplyError::DuplicateSpawn(*network_id));
            }
            Some(InboundEntityLeaseState::Reserved) => {
                let entity = entity.ok_or(EcsIrClientApplyError::CommitInvariant(
                    "reserved ECS IR lease has no physical mapping",
                ))?;
                ensure_alive(world, *network_id, entity)?;
                SpawnLeasePlan::Reserved(entity)
            }
            None => match entity {
                Some(entity) => {
                    ensure_alive(world, *network_id, entity)?;
                    SpawnLeasePlan::ExistingPhysical(entity)
                }
                None => {
                    new_spawn_count += 1;
                    SpawnLeasePlan::NewPhysical
                }
            },
        };
        spawns.push(SpawnPlan {
            network_id: *network_id,
            lease,
        });
        if current_ownership.is_some_and(|ownership| ownership.contains_key(network_id)) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "new ECS IR lease already has script ownership",
            ));
        }
        ownership_updates.insert(*network_id, Some(ScriptOwnership::default()));
    }
    mappings.check_capacity(peer, new_spawn_count.saturating_sub(removed_physical_count))?;
    let spawn_leases = spawns
        .iter()
        .map(|spawn| (spawn.network_id, spawn.lease))
        .collect::<BTreeMap<_, _>>();

    let touched = by_entity
        .keys()
        .chain(removals.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    let mut entities = Vec::with_capacity(touched.len());
    for network_id in touched {
        let (target, ownership) = if spawned.contains(&network_id) {
            let lease =
                spawn_leases
                    .get(&network_id)
                    .ok_or(EcsIrClientApplyError::CommitInvariant(
                        "touched spawn has no spawn plan",
                    ))?;
            let existing = match lease {
                SpawnLeasePlan::Reserved(entity) | SpawnLeasePlan::ExistingPhysical(entity) => {
                    Some(*entity)
                }
                SpawnLeasePlan::NewPhysical => None,
            };
            (
                EntityTarget::Spawn {
                    network_id,
                    existing,
                },
                ScriptOwnership::default(),
            )
        } else {
            let entity = mappings
                .resolve_inbound(peer, network_id)?
                .ok_or(EcsIrClientApplyError::UnknownNetworkEntity(network_id))?;
            match mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr)? {
                Some(InboundEntityLeaseState::Active) => {}
                Some(InboundEntityLeaseState::Reserved) => {
                    return Err(EcsIrClientApplyError::UnhydratedReservedEntity(network_id));
                }
                None => return Err(EcsIrClientApplyError::UnknownNetworkEntity(network_id)),
            }
            ensure_alive(world, network_id, entity)?;
            let ownership = current_ownership
                .and_then(|ownership| ownership.get(&network_id))
                .cloned()
                .ok_or(EcsIrClientApplyError::MissingScriptOwnership(network_id))?;
            ownership.validate(network_id)?;
            (EntityTarget::Existing(entity), ownership)
        };
        let (plan, next_ownership, network_references) = prepare_entity(
            world,
            Some(catalog),
            metadata,
            requirements,
            network_id,
            target,
            EntityMutationInput {
                incoming: by_entity.remove(&network_id).unwrap_or_default(),
                removals: removals.remove(&network_id).unwrap_or_default(),
                current_network_references: current_reference_mappings
                    .and_then(|mappings| mappings.get(&network_id))
                    .cloned()
                    .unwrap_or_default(),
                current_ownership: ownership,
                release_all: false,
                physical_despawn: false,
            },
        )?;
        has_retirements |= plan
            .references
            .as_ref()
            .is_some_and(|references| !references.retirements.is_empty());
        reference_mapping_updates.insert(
            network_id,
            (!network_references.is_empty()).then_some(network_references),
        );
        ownership_updates.insert(network_id, Some(next_ownership));
        entities.push(plan);
    }

    let mut projected_reference_entities = current_reference_mappings.map_or(0, BTreeMap::len);
    for (network_id, next) in &reference_mapping_updates {
        let current =
            current_reference_mappings.is_some_and(|mappings| mappings.contains_key(network_id));
        match (current, next.is_some()) {
            (false, true) => projected_reference_entities += 1,
            (true, false) => projected_reference_entities -= 1,
            _ => {}
        }
    }
    if projected_reference_entities > MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
        return Err(EcsIrClientApplyError::ReferenceEntityLimit {
            limit: MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER,
        });
    }
    let reference_deltas = reference_mapping_updates.iter().map(|(network_id, next)| {
        let previous = current_reference_mappings
            .and_then(|mappings| mappings.get(network_id))
            .map_or(0, NetworkReferenceMap::len);
        let next = next.as_ref().map_or(0, NetworkReferenceMap::len);
        (previous, next)
    });
    let reference_mapping_count =
        project_reference_mapping_count(current_reference_mapping_count, reference_deltas)?;

    let ownership_deltas = ownership_updates.iter().map(|(network_id, next)| {
        let previous = current_ownership
            .and_then(|ownership| ownership.get(network_id))
            .map_or(0, ScriptOwnership::len);
        let next = next.as_ref().map_or(0, ScriptOwnership::len);
        (previous, next)
    });
    let owned_script_count =
        project_owned_script_count(current_owned_script_count, ownership_deltas)?;

    if has_retirements && !has_managed_dispatch_callback(world) {
        return Err(EcsIrClientApplyError::MissingRetirementDispatcher);
    }
    Ok(BatchPlan {
        spawns,
        despawns,
        entities,
        has_retirements,
        reference_mapping_updates: reference_mapping_updates.into_iter().collect(),
        reference_mapping_count,
        ownership_updates: ownership_updates.into_iter().collect(),
        owned_script_count,
    })
}

fn snapshot_metadata(
    world: &World,
    catalog: &ScriptReplicationCatalog,
) -> Result<MetadataSnapshot, EcsIrClientApplyError> {
    let script_types = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    if script_types.active_revision() != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active: script_types.active_revision(),
        });
    }
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(EcsIrClientApplyError::MissingManagedScriptStore);
    }
    ensure_storage_component::<PendingScriptFields>(world, "PendingScriptFields")?;
    ensure_storage_component::<ScriptReferenceTable>(world, "ScriptReferenceTable")?;
    let mut scripts = BTreeMap::new();
    for script_type_id in script_types.iter_script_types() {
        let info = script_types.active_info(*script_type_id).ok_or(
            EcsIrClientApplyError::MissingScriptMetadata {
                script_type_id: script_type_id.0,
            },
        )?;
        let entry = field_map.get_by_id(script_type_id.0).cloned().ok_or(
            EcsIrClientApplyError::MissingScriptFieldMap {
                script_type_id: script_type_id.0,
            },
        )?;
        validate_storage_metadata(script_type_id.0, info, &entry)?;
        let packet_layout_id = field_map
            .script_packet_layout_id(script_type_id.0)
            .map_err(|_| EcsIrClientApplyError::MissingScriptPacketLayout {
                script_type_id: script_type_id.0,
            })?;
        scripts.insert(
            script_type_id.0,
            ScriptMetadata {
                type_name: info.name.clone(),
                packet_layout_id,
                blob_size: info.field_blob_size,
                callback_mask: info.callback_mask,
                required: info.required_components.clone(),
                field_map: entry,
            },
        );
    }
    Ok(MetadataSnapshot {
        scripts,
        reference_schema: field_map.reference_schema(),
    })
}

fn client_schema_key(
    world: &World,
    catalog: &ScriptReplicationCatalog,
) -> Result<ClientSchemaKey, EcsIrClientApplyError> {
    let script_types = world
        .get_resource::<ScriptTypeMap>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    let active = script_types.active_revision();
    if active != catalog.registration_revision() {
        return Err(EcsIrClientApplyError::RegistrationRevisionMismatch {
            catalog: catalog.registration_revision(),
            active,
        });
    }
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(EcsIrClientApplyError::MissingFieldMap)?;
    Ok(ClientSchemaKey {
        registration_revision: active,
        schema_digest: catalog.schema().digest(),
        field_map_instance_id: field_map.instance_id(),
    })
}

fn validate_storage_metadata(
    script_type_id: u64,
    info: &acacia_scripting_core::script_type_map::ScriptTypeInfo,
    entry: &FieldBlobEntry,
) -> Result<(), EcsIrClientApplyError> {
    let expected = entry.blob_size as usize;
    if info.field_blob_size != expected || entry.default_blob.len() != expected {
        return Err(EcsIrClientApplyError::FixedStorageMetadata { script_type_id });
    }
    Ok(())
}

fn ensure_storage_component<T: 'static>(
    world: &World,
    name: &'static str,
) -> Result<(), EcsIrClientApplyError> {
    let component_id = ComponentTypeId::of::<T>();
    if world
        .component_registry()
        .get(component_id)
        .is_some_and(|component| component.layout == std::alloc::Layout::new::<T>())
    {
        Ok(())
    } else {
        Err(EcsIrClientApplyError::MissingStorageComponent(name))
    }
}

fn ensure_alive(
    world: &World,
    network_id: NetworkEntityId,
    entity: Entity,
) -> Result<(), EcsIrClientApplyError> {
    if world.is_alive(entity) {
        Ok(())
    } else {
        Err(EcsIrClientApplyError::DeadMappedEntity { network_id, entity })
    }
}

fn preflight_entity_teardown(
    world: &World,
    entities: impl IntoIterator<Item = Entity>,
) -> Result<(), EcsIrClientApplyError> {
    let mut retirement_count = 0usize;
    for entity in entities {
        if !world.is_alive(entity) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "replica cleanup target is not alive",
            ));
        }
        if let Some(table) = world.get_component::<ScriptReferenceTable>(entity) {
            retirement_count = retirement_count
                .checked_add(table.preflight_drain_gc_handles()?)
                .ok_or(EcsIrClientApplyError::CommitInvariant(
                    "replica reference retirement count overflowed",
                ))?;
        }
    }
    if retirement_count != 0 && !has_managed_dispatch_callback(world) {
        return Err(EcsIrClientApplyError::MissingRetirementDispatcher);
    }
    Ok(())
}

fn prepare_entity(
    world: &World,
    catalog: Option<&ScriptReplicationCatalog>,
    metadata: &MetadataSnapshot,
    requirements: &CompiledRequirementPlan,
    network_id: NetworkEntityId,
    target: EntityTarget,
    input: EntityMutationInput,
) -> Result<(EntityPlan, ScriptOwnership, NetworkReferenceMap), EcsIrClientApplyError> {
    let EntityMutationInput {
        incoming,
        removals,
        current_network_references,
        current_ownership,
        release_all,
        physical_despawn,
    } = input;
    current_ownership.validate(network_id)?;
    if release_all && (!incoming.is_empty() || !removals.is_empty()) {
        return Err(EcsIrClientApplyError::CommitInvariant(
            "release-all entity mutation carries script deltas",
        ));
    }
    let has_incoming = !incoming.is_empty();
    let incoming_script_ids = incoming
        .iter()
        .map(|script| script.key.script_type_id())
        .collect::<BTreeSet<_>>();
    let existing = match target {
        EntityTarget::Existing(entity) => Some(entity),
        EntityTarget::Spawn { existing, .. } => existing,
    };
    let store = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(EcsIrClientApplyError::MissingManagedScriptStore)?;
    let mut dynamic = existing
        .and_then(|entity| store.dynamic_fields(entity).cloned())
        .unwrap_or_default();
    let mut pending = existing
        .and_then(|entity| world.get_component::<PendingScriptFields>(entity).cloned())
        .unwrap_or_default();
    let mut present_scripts = BTreeSet::new();
    if let Some(entity) = existing {
        for (script_type_id, script) in &metadata.scripts {
            if script_present(world, entity, script) {
                present_scripts.insert(*script_type_id);
            }
        }
    }
    for script_type_id in current_ownership.all() {
        if !present_scripts.contains(&script_type_id) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "owned script storage disappeared before ECS IR mutation",
            ));
        }
    }

    let local_roots = present_scripts
        .iter()
        .filter(|script_type_id| !current_ownership.contains(**script_type_id))
        .copied()
        .collect::<BTreeSet<_>>();
    let local_closure = requirements.closure(local_roots)?;
    let mut next_direct = if release_all {
        BTreeSet::new()
    } else {
        current_ownership.direct.clone()
    };
    for script in &incoming {
        let script_type_id = script.key.script_type_id();
        if present_scripts.contains(&script_type_id) && !current_ownership.contains(script_type_id)
        {
            return Err(EcsIrClientApplyError::LocalScriptCollision {
                entity: network_id,
                script_type_id,
            });
        }
        next_direct.insert(script_type_id);
    }
    for removal in &removals {
        let script_type_id = removal.script_type_id();
        if !current_ownership.direct.contains(&script_type_id) {
            return Err(EcsIrClientApplyError::UnownedScriptRemoval {
                entity: network_id,
                script_type_id,
            });
        }
        next_direct.remove(&script_type_id);
    }
    let network_closure = requirements.closure(next_direct.iter().copied())?;
    let next_automatic = network_closure
        .iter()
        .filter(|script_type_id| {
            !next_direct.contains(script_type_id) && !local_closure.contains(script_type_id)
        })
        .copied()
        .collect::<BTreeSet<_>>();
    let next_ownership = ScriptOwnership {
        direct: next_direct,
        automatic: next_automatic,
    };
    next_ownership.validate(network_id)?;
    let post_scripts = local_closure
        .union(&network_closure)
        .copied()
        .collect::<BTreeSet<_>>();
    let new_scripts = post_scripts
        .difference(&present_scripts)
        .copied()
        .collect::<BTreeSet<_>>();
    for script_type_id in &new_scripts {
        let info = &metadata.scripts[script_type_id];
        if pending_origin(&pending, &info.type_name).is_some() {
            return Err(EcsIrClientApplyError::PendingStorageConflict {
                script_type_id: *script_type_id,
            });
        }
    }

    let removed_scripts = present_scripts
        .difference(&post_scripts)
        .copied()
        .collect::<Vec<_>>();
    let mut removal_plans = Vec::with_capacity(removed_scripts.len());
    for script_type_id in removed_scripts {
        let info = metadata
            .scripts
            .get(&script_type_id)
            .ok_or(EcsIrClientApplyError::MissingScriptMetadata { script_type_id })?;
        if !current_ownership.contains(script_type_id) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "ECS IR mutation attempted to prune local script state",
            ));
        }
        removal_plans.push(RemovalPlan { script_type_id });
        dynamic.remove_script(script_type_id);
        remove_pending_script(&mut pending, &info.type_name);
    }

    requirements.validate_closure(&post_scripts)?;
    requirements.order_removals(&mut removal_plans);

    let mut fixed = BTreeMap::<u64, Vec<u8>>::new();
    for script_type_id in &new_scripts {
        let info = &metadata.scripts[script_type_id];
        pending.insert_existing_native(info.type_name.clone());
        fixed.insert(*script_type_id, info.field_map.default_blob.clone());
    }
    for script in &incoming {
        let script_type_id = script.key.script_type_id();
        let info = &metadata.scripts[&script_type_id];
        if let std::collections::btree_map::Entry::Vacant(entry) = fixed.entry(script_type_id) {
            entry.insert(read_fixed_blob(
                world,
                existing,
                network_id,
                script_type_id,
                info,
            )?);
        }
    }

    let needs_reference_import = incoming
        .iter()
        .any(|script| script.apply.references().is_some());
    let live_table =
        existing.and_then(|entity| world.get_component::<ScriptReferenceTable>(entity));
    if !current_network_references.is_empty() && live_table.is_none() {
        return Err(EcsIrClientApplyError::MissingReferenceTable(network_id));
    }
    let has_reference_scripts = post_scripts
        .iter()
        .any(|script_type_id| script_has_references(&metadata.scripts[script_type_id].field_map));
    let local_has_reference_scripts = local_closure
        .iter()
        .any(|script_type_id| script_has_references(&metadata.scripts[script_type_id].field_map));
    let mut reference_base =
        live_table.map(|table| (table.owner(), table.revision(), table.graph_revision()));
    let mut staged_table = if let Some(table) = live_table {
        Some(table.staged_snapshot())
    } else if needs_reference_import || has_reference_scripts {
        let mut table = ScriptReferenceTable::new(metadata.reference_schema.clone());
        if let Some(entity) = existing {
            table.bind_entity(entity)?;
        }
        reference_base = None;
        Some(table)
    } else {
        None
    };
    let mut network_reference_context =
        NetworkReferenceApplyContext::new(current_network_references);
    let mut storage = Vec::<(u64, PreparedScriptStorageApply)>::with_capacity(incoming.len());
    if let Some(table) = staged_table.as_mut() {
        let mut transaction = table.transaction();
        for script in incoming {
            let script_type_id = script.key.script_type_id();
            let prepared = if let Some(references) = script.apply.references() {
                let catalog = catalog.ok_or(EcsIrClientApplyError::CommitInvariant(
                    "reference-bearing incoming script has no replication catalog",
                ))?;
                let schema = catalog
                    .record(script_type_id)
                    .ok_or(EcsIrClientApplyError::MissingScriptMetadata { script_type_id })?;
                let resolved = resolve_script_reference_fields_in_transaction(
                    schema,
                    references.fields(),
                    references.attachment(),
                    &metadata.reference_schema,
                    &mut transaction,
                    &mut network_reference_context,
                )?;
                script.apply.resolve_references(catalog, resolved)?
            } else {
                script.apply.into_parts().0
            };
            storage.push((script_type_id, prepared));
        }
        transaction.commit()?;
    } else {
        for script in incoming {
            let script_type_id = script.key.script_type_id();
            if script.apply.references().is_some() {
                return Err(EcsIrClientApplyError::MissingReferenceTable(network_id));
            }
            storage.push((script_type_id, script.apply.into_parts().0));
        }
    }
    for (script_type_id, prepared) in storage {
        let fixed_blob = fixed.get_mut(&script_type_id).map(Vec::as_mut_slice);
        prepared.commit(fixed_blob, Some(&mut dynamic))?;
    }
    for script_type_id in &new_scripts {
        seed_dynamic_defaults(
            &mut dynamic,
            *script_type_id,
            &metadata.scripts[script_type_id].field_map,
        )?;
    }

    let references = if let Some(mut table) = staged_table {
        let mut roots = Vec::new();
        let mut network_roots = Vec::new();
        for script_type_id in &post_scripts {
            let info = &metadata.scripts[script_type_id];
            if !script_has_references(&info.field_map) {
                continue;
            }
            let fixed_blob = match fixed.get(script_type_id) {
                Some(bytes) => bytes.clone(),
                None => read_fixed_blob(world, existing, network_id, *script_type_id, info)?,
            };
            let payload = complete_reference_payload(*script_type_id, info, fixed_blob, &dynamic)?;
            let script_roots = table.roots_from_script_payload(*script_type_id, &payload)?;
            if next_ownership.contains(*script_type_id) {
                network_roots.extend(script_roots.iter().copied());
            }
            roots.extend(script_roots);
        }
        let network_mark = table.mark(&network_roots)?;
        network_reference_context
            .mappings_mut()
            .retain_reachable(&network_mark);
        let collected = table.mark_and_sweep(&roots)?;
        let retirements = retirement_identities(table.owner().get(), &collected);
        let remove_component =
            reference_base.is_some() && table.is_empty() && !local_has_reference_scripts;
        if reference_base.is_none() && table.is_empty() {
            None
        } else {
            Some(ReferencePlan {
                base: reference_base,
                staged: table,
                remove_component,
                retirements,
            })
        }
    } else {
        network_reference_context =
            NetworkReferenceApplyContext::new(NetworkReferenceMap::default());
        None
    };
    let network_references = network_reference_context.into_mappings();

    let storage_writes = fixed
        .into_iter()
        .map(|(script_type_id, fixed_fields)| {
            let script = &metadata.scripts[&script_type_id];
            ScriptStorageWrite {
                script_type_id,
                fixed_fields,
                insert: new_scripts.contains(&script_type_id),
                callback_mask: script.callback_mask,
            }
        })
        .collect();
    let mut touched_script_ids = incoming_script_ids
        .into_iter()
        .map(|script_type_id| (script_type_id, false))
        .collect::<BTreeMap<_, _>>();
    touched_script_ids.extend(
        new_scripts
            .iter()
            .map(|script_type_id| (*script_type_id, false)),
    );
    touched_script_ids.extend(
        removal_plans
            .iter()
            .map(|removal| (removal.script_type_id, true)),
    );
    if physical_despawn {
        touched_script_ids.extend(
            present_scripts
                .into_iter()
                .map(|script_type_id| (script_type_id, true)),
        );
    }
    let existing_entity = match &target {
        EntityTarget::Existing(entity) => Some(*entity),
        EntityTarget::Spawn { existing, .. } => *existing,
    };
    let touched_scripts = touched_script_ids
        .into_iter()
        .map(|(script_type_id, removed)| {
            let attachment_identity = existing_entity
                .and_then(|entity| {
                    world
                        .resource::<ManagedScriptStore>()
                        .get(entity, ScriptTypeId(script_type_id))
                })
                .map(ManagedScriptEntry::attachment_identity)
                .filter(|identity| *identity != 0);
            TouchedScript {
                script_type_id,
                packet_layout_id: metadata.scripts[&script_type_id].packet_layout_id,
                attachment_identity,
                removed,
            }
        })
        .collect();
    Ok((
        EntityPlan {
            network_id,
            target,
            storage_writes,
            dynamic,
            dynamic_changed: has_incoming || !new_scripts.is_empty() || !removal_plans.is_empty(),
            pending,
            pending_changed: !new_scripts.is_empty() || !removal_plans.is_empty(),
            removals: removal_plans,
            references,
            touched_scripts,
        },
        next_ownership,
        network_references,
    ))
}

fn script_present(world: &World, entity: Entity, script: &ScriptMetadata) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, ScriptTypeId(script.field_map.type_id)))
        || world
            .get_component::<PendingScriptFields>(entity)
            .and_then(|pending| pending_origin(pending, &script.type_name))
            == Some(PendingScriptFieldOrigin::ExistingNativeStorage)
}

fn pending_origin(
    pending: &PendingScriptFields,
    type_name: &str,
) -> Option<PendingScriptFieldOrigin> {
    pending.origin(type_name).or_else(|| {
        let simple = type_name.rsplit('.').next()?;
        (simple != type_name)
            .then(|| pending.origin(simple))
            .flatten()
    })
}

fn remove_pending_script(pending: &mut PendingScriptFields, type_name: &str) {
    pending.remove(type_name);
    if let Some(simple) = type_name.rsplit('.').next() {
        if simple != type_name {
            pending.remove(simple);
        }
    }
}

fn read_fixed_blob(
    world: &World,
    entity: Option<Entity>,
    network_id: NetworkEntityId,
    script_type_id: u64,
    info: &ScriptMetadata,
) -> Result<Vec<u8>, EcsIrClientApplyError> {
    if info.blob_size == 0 {
        return Ok(Vec::new());
    }
    let entity = entity.ok_or(EcsIrClientApplyError::MissingFixedStorage {
        entity: network_id,
        script_type_id,
    })?;
    let Some(bytes) = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, ScriptTypeId(script_type_id)))
        .map(|entry| entry.fixed_fields())
    else {
        return Err(EcsIrClientApplyError::MissingFixedStorage {
            entity: network_id,
            script_type_id,
        });
    };
    if bytes.len() != info.blob_size {
        return Err(EcsIrClientApplyError::FixedStorageMetadata { script_type_id });
    }
    Ok(bytes.to_vec())
}

fn seed_dynamic_defaults(
    dynamic: &mut DynamicScriptFields,
    script_type_id: u64,
    entry: &FieldBlobEntry,
) -> Result<(), EcsIrClientApplyError> {
    for field in &entry.dynamic_fields {
        if dynamic.get(script_type_id, &field.name).is_some() {
            continue;
        }
        let bytes = dynamic_default(&entry.dynamic_defaults, &field.name).ok_or_else(|| {
            EcsIrClientApplyError::MissingDynamicDefault {
                script_type_id,
                field_name: field.name.clone(),
            }
        })?;
        dynamic.set(
            script_type_id,
            field.name.clone(),
            DynamicFieldValue::binary(bytes.to_vec()),
        );
    }
    Ok(())
}

fn dynamic_default<'a>(defaults: &'a [DynamicFieldDefault], name: &str) -> Option<&'a [u8]> {
    defaults
        .iter()
        .find(|default| default.name == name)
        .map(|default| default.bytes.as_slice())
}

fn script_has_references(entry: &FieldBlobEntry) -> bool {
    entry
        .fields
        .iter()
        .any(|field| field.type_tag == FIELD_TAG_REFERENCE_RID)
        || entry
            .dynamic_fields
            .iter()
            .any(|field| field.contains_reference_rid())
}

fn complete_reference_payload(
    script_type_id: u64,
    info: &ScriptMetadata,
    fixed: Vec<u8>,
    dynamic: &DynamicScriptFields,
) -> Result<ReferencePayload, EcsIrClientApplyError> {
    let mut values = BTreeMap::new();
    for field in &info.field_map.dynamic_fields {
        let bytes = dynamic
            .get(script_type_id, &field.name)
            .map(|value| value.bytes.clone())
            .or_else(|| {
                dynamic_default(&info.field_map.dynamic_defaults, &field.name).map(<[u8]>::to_vec)
            })
            .ok_or_else(|| EcsIrClientApplyError::MissingDynamicDefault {
                script_type_id,
                field_name: field.name.clone(),
            })?;
        values.insert(field.name.clone(), bytes);
    }
    Ok(ReferencePayload::new(fixed, values))
}

fn retirement_identities(owner: u64, collected: &[CollectedReference]) -> Vec<RetirementIdentity> {
    collected
        .iter()
        .filter(|collected| collected.entry().gc_handle().0 != 0)
        .map(|collected| RetirementIdentity {
            table_owner_id: owner,
            reference_id: collected.id().get(),
            concrete_type_id: collected.entry().concrete_type_id(),
            layout_id: collected.entry().layout_id().get(),
            gc_handle: collected.entry().gc_handle().0,
            reason: 0,
        })
        .collect()
}

fn reject_managed_dispatch_reentry(world: &World) -> Result<(), EcsIrClientApplyError> {
    if let Some(active) = world.get_resource::<ActiveManagedDispatchSerial>() {
        return Err(EcsIrClientApplyError::ManagedDispatchReentry {
            serial: active.get(),
        });
    }
    Ok(())
}

fn run_once_in_dispatch_scope<T>(
    world: &mut World,
    operation: impl FnOnce(&mut World) -> Result<T, EcsIrClientApplyError>,
) -> Result<T, EcsIrClientApplyError> {
    let Some(scope) = world.get_resource::<ScriptDispatchScope>().copied() else {
        if has_managed_dispatch_callback(world) {
            return Err(EcsIrClientApplyError::MissingDispatchScope);
        }
        return operation(world);
    };
    let mut operation = Some(operation);
    let mut result = None;
    let mut invocations = 0usize;
    let mut callback = |world: &mut World| {
        invocations = invocations
            .checked_add(1)
            .expect("script dispatch scope invocation count overflow");
        let Some(operation) = operation.take() else {
            return;
        };
        result = Some(operation(world));
    };
    let accepted = scope.run(world, &mut callback);
    drop(callback);
    if invocations != 1 {
        if result.is_some() {
            panic!(
                "script dispatch scope violated ECS IR exact-once after applying the transaction"
            );
        }
        if operation.is_none() {
            panic!("script dispatch scope swallowed an ECS IR transaction panic");
        }
        return if accepted {
            Err(EcsIrClientApplyError::DispatchScopeInvocation)
        } else {
            Err(EcsIrClientApplyError::DispatchScopeRejected)
        };
    }
    if result.is_none() && operation.is_none() {
        panic!("script dispatch scope swallowed an ECS IR transaction panic");
    }
    if !accepted {
        if result.is_some() {
            panic!("script dispatch scope rejected an applied ECS IR transaction");
        }
        return Err(EcsIrClientApplyError::DispatchScopeRejected);
    }
    result.expect("exactly one ECS IR scope invocation must produce a result")
}

fn preflight_commit_batch(
    world: &World,
    peer: ConnectionId,
    plan: &BatchPlan,
) -> Result<(), EcsIrClientApplyError> {
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(EcsIrClientApplyError::MissingManagedScriptStore);
    }
    if plan.has_retirements && !has_managed_dispatch_callback(world) {
        return Err(EcsIrClientApplyError::MissingRetirementDispatcher);
    }
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    let mut removed_physical_count = 0usize;
    for despawn in &plan.despawns {
        if mappings.resolve_inbound(peer, despawn.network_id)? != Some(despawn.entity)
            || mappings.inbound_state(peer, despawn.network_id, InboundEntityDomain::EcsIr)?
                != Some(despawn.lease_state)
            || !world.is_alive(despawn.entity)
            || mappings.inbound_release_removes_physical(
                peer,
                despawn.network_id,
                InboundEntityDomain::EcsIr,
            )? != despawn.physical_removed
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "despawn target changed after preparation",
            ));
        }
        removed_physical_count += usize::from(despawn.physical_removed);
    }
    preflight_entity_teardown(
        world,
        plan.despawns
            .iter()
            .filter(|despawn| despawn.physical_removed)
            .map(|despawn| despawn.entity),
    )?;

    let mut spawn_targets = BTreeMap::new();
    let mut new_spawn_count = 0usize;
    for spawn in &plan.spawns {
        if spawn_targets
            .insert(spawn.network_id, spawn.lease)
            .is_some()
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "spawn plan contains a duplicate network entity",
            ));
        }
        match spawn.lease {
            SpawnLeasePlan::Reserved(entity)
                if mappings.resolve_inbound(peer, spawn.network_id)? == Some(entity)
                    && mappings.inbound_state(
                        peer,
                        spawn.network_id,
                        InboundEntityDomain::EcsIr,
                    )? == Some(InboundEntityLeaseState::Reserved)
                    && world.is_alive(entity) => {}
            SpawnLeasePlan::Reserved(_) => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "reserved spawn changed after preparation",
                ));
            }
            SpawnLeasePlan::ExistingPhysical(entity)
                if mappings.resolve_inbound(peer, spawn.network_id)? == Some(entity)
                    && mappings
                        .inbound_state(peer, spawn.network_id, InboundEntityDomain::EcsIr)?
                        .is_none()
                    && world.is_alive(entity) => {}
            SpawnLeasePlan::ExistingPhysical(_) => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "shared physical spawn changed after preparation",
                ));
            }
            SpawnLeasePlan::NewPhysical
                if mappings.resolve_inbound(peer, spawn.network_id)?.is_none() =>
            {
                new_spawn_count += 1;
            }
            SpawnLeasePlan::NewPhysical => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new spawn became mapped after preparation",
                ));
            }
        }
    }
    mappings
        .check_capacity(peer, new_spawn_count.saturating_sub(removed_physical_count))
        .map_err(|_| {
            EcsIrClientApplyError::CommitInvariant(
                "network entity capacity changed after preparation",
            )
        })?;

    for entity_plan in plan.entities.iter().chain(
        plan.despawns
            .iter()
            .filter_map(|despawn| despawn.cleanup.as_ref()),
    ) {
        let (target_entity, target_is_new_physical) = match entity_plan.target {
            EntityTarget::Existing(entity) => {
                if mappings.resolve_inbound(peer, entity_plan.network_id)? != Some(entity)
                    || mappings.inbound_state(
                        peer,
                        entity_plan.network_id,
                        InboundEntityDomain::EcsIr,
                    )? != Some(InboundEntityLeaseState::Active)
                    || !world.is_alive(entity)
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "entity plan target changed after preparation",
                    ));
                }
                (Some(entity), false)
            }
            EntityTarget::Spawn {
                network_id,
                existing,
            } => {
                if network_id != entity_plan.network_id {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "entity plan spawn identity changed after preparation",
                    ));
                }
                let lease = spawn_targets.get(&network_id).ok_or(
                    EcsIrClientApplyError::CommitInvariant(
                        "entity plan references an absent spawn",
                    ),
                )?;
                let entity = match lease {
                    SpawnLeasePlan::Reserved(entity) | SpawnLeasePlan::ExistingPhysical(entity) => {
                        Some(*entity)
                    }
                    SpawnLeasePlan::NewPhysical => None,
                };
                if entity != existing {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "entity plan reused spawn target changed after preparation",
                    ));
                }
                (entity, existing.is_none())
            }
        };
        let store = world
            .get_resource::<ManagedScriptStore>()
            .ok_or(EcsIrClientApplyError::MissingManagedScriptStore)?;
        for storage in &entity_plan.storage_writes {
            let existing = target_entity
                .and_then(|entity| store.get(entity, ScriptTypeId(storage.script_type_id)));
            if storage.insert {
                if existing.is_some() {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "new script storage appeared after preparation",
                    ));
                }
            } else if existing
                .is_none_or(|entry| entry.fixed_fields().len() != storage.fixed_fields.len())
            {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "existing script storage changed after preparation",
                ));
            }
        }
        for removal in &entity_plan.removals {
            let Some(entity) = target_entity else {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new entity cannot remove script storage",
                ));
            };
            if !store.contains(entity, ScriptTypeId(removal.script_type_id)) {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "removed script storage disappeared after preparation",
                ));
            }
        }
        let Some(references) = entity_plan.references.as_ref() else {
            continue;
        };
        references.staged.validate_graph()?;
        match references.base {
            Some((owner, revision, graph_revision)) => {
                if target_is_new_physical {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "new spawn unexpectedly has a reference-table base",
                    ));
                }
                let entity = target_entity.ok_or(EcsIrClientApplyError::CommitInvariant(
                    "new spawn unexpectedly has a reference-table base",
                ))?;
                let live = world.get_component::<ScriptReferenceTable>(entity).ok_or(
                    EcsIrClientApplyError::CommitInvariant(
                        "reference table disappeared after preparation",
                    ),
                )?;
                if live.owner() != owner
                    || live.revision() != revision
                    || live.graph_revision() != graph_revision
                    || live.entity() != references.staged.entity()
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "reference table changed after preparation",
                    ));
                }
            }
            None => {
                if references.remove_component {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "new reference table cannot be removed",
                    ));
                }
                if target_is_new_physical {
                    if references.staged.entity().is_some()
                        || target_entity.is_some_and(|entity| {
                            world
                                .get_component::<ScriptReferenceTable>(entity)
                                .is_some()
                        })
                    {
                        return Err(EcsIrClientApplyError::CommitInvariant(
                            "new reference table target changed after preparation",
                        ));
                    }
                } else {
                    let entity = target_entity.ok_or(EcsIrClientApplyError::CommitInvariant(
                        "existing reference table target disappeared",
                    ))?;
                    if world
                        .get_component::<ScriptReferenceTable>(entity)
                        .is_some()
                        || references.staged.entity() != Some(entity)
                    {
                        return Err(EcsIrClientApplyError::CommitInvariant(
                            "new reference table target changed after preparation",
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn commit_batch(world: &mut World, peer: ConnectionId, plan: BatchPlan) {
    let BatchPlan {
        spawns,
        despawns,
        entities,
        has_retirements,
        reference_mapping_updates: _,
        reference_mapping_count: _,
        ownership_updates: _,
        owned_script_count: _,
    } = plan;
    if has_retirements {
        assert!(
            has_managed_dispatch_callback(world),
            "managed reference retirement dispatcher disappeared after commit preflight"
        );
    }
    let no_spawned_entities = BTreeMap::new();
    for mut despawn in despawns {
        let observer_installed = world
            .get_resource::<ScriptTeardownObserverInstalled>()
            .is_some();
        if despawn.physical_removed {
            if !observer_installed {
                with_script_entity_retiring(world, despawn.entity, |world| {
                    fire_entity_script_teardown(world, despawn.entity);
                    world
                        .resource_mut::<ManagedScriptStore>()
                        .remove_entity(despawn.entity);
                    fire_entity_reference_teardown(world, despawn.entity)
                        .expect("reference teardown failed after cleanup preflight");
                    dispatch_controls(
                        world,
                        &[DispatchControlBatch::EntityDestroyed {
                            entity_bits: entity_bits(despawn.entity),
                        }],
                    );
                });
            }
            if !world.despawn(despawn.entity) {
                panic!("despawn target died during teardown");
            }
        } else if let Some(cleanup) = despawn.cleanup.take() {
            commit_entity_plan(world, cleanup, &no_spawned_entities);
        }
        let release = world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(peer, despawn.network_id, InboundEntityDomain::EcsIr)
            .expect("despawn mapping changed after commit preflight");
        if release.entity != despawn.entity || release.physical_removed != despawn.physical_removed
        {
            panic!("despawn mapping changed after commit preflight");
        }
    }

    let mut spawned_entities = BTreeMap::new();
    for spawn in &spawns {
        let entity = match spawn.lease {
            SpawnLeasePlan::Reserved(reserved) => {
                let hydrated = world
                    .resource_mut::<NetworkEntityMappings>()
                    .hydrate_reserved(peer, spawn.network_id, InboundEntityDomain::EcsIr)
                    .expect("reserved spawn changed after commit preflight");
                if hydrated != Some(reserved) {
                    panic!("reserved spawn changed after commit preflight");
                }
                reserved
            }
            SpawnLeasePlan::ExistingPhysical(entity) => {
                if world
                    .resource_mut::<NetworkEntityMappings>()
                    .insert(peer, spawn.network_id, entity, InboundEntityDomain::EcsIr)
                    .is_err()
                {
                    panic!("shared physical spawn lease failed after commit preflight");
                }
                entity
            }
            SpawnLeasePlan::NewPhysical => {
                let entity = world.spawn();
                if world
                    .resource_mut::<NetworkEntityMappings>()
                    .insert(peer, spawn.network_id, entity, InboundEntityDomain::EcsIr)
                    .is_err()
                {
                    world.despawn(entity);
                    panic!("new spawn mapping failed after commit preflight");
                }
                entity
            }
        };
        spawned_entities.insert(spawn.network_id, entity);
    }

    for entity_plan in entities {
        commit_entity_plan(world, entity_plan, &spawned_entities);
    }
}

fn commit_entity_plan(
    world: &mut World,
    entity_plan: EntityPlan,
    spawned_entities: &BTreeMap<NetworkEntityId, Entity>,
) {
    let entity = match entity_plan.target {
        EntityTarget::Existing(entity) => entity,
        EntityTarget::Spawn { network_id, .. } => *spawned_entities
            .get(&network_id)
            .expect("spawned entity is absent after commit preflight"),
    };
    if !world.is_alive(entity) {
        panic!("target entity died during commit");
    }

    for removal in &entity_plan.removals {
        fire_script_teardown(world, entity, removal.script_type_id);
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(entity, ScriptTypeId(removal.script_type_id))
            .expect("removed script storage disappeared after commit preflight");
    }
    {
        let store = world.resource_mut::<ManagedScriptStore>();
        for storage in entity_plan.storage_writes {
            let script_type_id = ScriptTypeId(storage.script_type_id);
            if storage.insert {
                let fixed_size = storage.fixed_fields.len();
                let slot = ScriptSlot::new(GCHandle(0), entity_bits(entity), storage.callback_mask);
                store
                    .insert(
                        entity,
                        script_type_id,
                        ManagedScriptEntry::new(slot, storage.fixed_fields),
                        fixed_size,
                    )
                    .expect("new script storage insertion failed after commit preflight");
            } else {
                let entry = store
                    .get_mut(entity, script_type_id)
                    .expect("existing script storage disappeared after commit preflight");
                assert_eq!(
                    entry.fixed_fields().len(),
                    storage.fixed_fields.len(),
                    "existing script fixed storage changed after commit preflight"
                );
                entry
                    .fixed_fields_mut()
                    .copy_from_slice(&storage.fixed_fields);
            }
        }
        if entity_plan.dynamic_changed {
            if let Some(dynamic) = store.dynamic_fields_mut(entity) {
                *dynamic = entity_plan.dynamic;
            } else if !entity_plan.dynamic.is_empty() {
                panic!(
                    "dynamic script storage has no owning managed scripts after commit preflight"
                );
            }
        }
    }
    if entity_plan.pending_changed {
        if entity_plan.pending.is_empty() {
            world.remove_component::<PendingScriptFields>(entity);
        } else {
            world.add_component(entity, entity_plan.pending);
        }
    }

    if let Some(mut references) = entity_plan.references {
        if references.staged.entity().is_none() {
            references
                .staged
                .bind_entity(entity)
                .expect("reference table binding failed after commit preflight");
        }
        if references.remove_component {
            if !world.remove_component::<ScriptReferenceTable>(entity) {
                panic!("reference table disappeared after commit preflight");
            }
        } else if let Some((owner, revision, _)) = references.base {
            let live = world
                .get_component_mut::<ScriptReferenceTable>(entity)
                .expect("reference table disappeared after commit preflight");
            live.commit_staged(owner, revision, references.staged)
                .expect("reference table commit failed after commit preflight");
        } else {
            world.add_component(entity, references.staged);
        }
        if !references.retirements.is_empty()
            && !dispatch_reference_retirements(world, entity_bits(entity), &references.retirements)
        {
            panic!("managed reference retirement dispatcher disappeared during commit");
        }
    }
}

fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | u64::from(entity.index())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use acacia_ecs::world::ComponentHook;
    use acacia_scripting_core::field_map::{
        canonical_network_schema_id, canonical_script_layout_fingerprint,
        seal_field_map_metadata_layout_fingerprints, DynamicFieldEntry, DynamicFieldKind,
        FieldEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract, ReferenceContractId,
        ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy,
        SerializedTypeOwnerKind, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, FIELD_TAG_REFERENCE_RID,
    };
    use acacia_scripting_core::script_packet::{
        DispatchControlRecord, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
        ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    };
    use acacia_scripting_core::script_teardown::ScriptTeardownObserverInstalled;
    use acacia_scripting_core::{
        CallbackMask, FfiEntity, GCHandle, ReferenceId, ReferenceSchema, ScriptDispatcher,
        ScriptMutationJournal, ScriptSlot,
    };

    use super::*;
    use crate::replication::script::{
        discover_script_replication_catalog, encode_script_snapshot, extract_script_snapshot,
        ScriptFieldRecord, ScriptFieldStorage, ScriptSnapshot,
    };
    use crate::replication::script_reference::{
        detach_script_reference_fields, NetworkReferenceId,
    };

    const SCRIPT_TYPE_ID: u64 = 0x1020_3040_5060_7080;
    const REQUIRED_SCRIPT_TYPE_ID: u64 = 0x2020_3040_5060_7080;
    const DEPENDENT_SCRIPT_TYPE_ID: u64 = 0x3020_3040_5060_7080;
    const LOCAL_ROOT_SCRIPT_TYPE_ID: u64 = 0x3120_3040_5060_7080;
    const REFERENCE_SCRIPT_A: u64 = 0x4020_3040_5060_7080;
    const REFERENCE_SCRIPT_B: u64 = 0x5020_3040_5060_7080;
    const REFERENCE_TYPE_ID: u64 = 0x60a1;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct ComponentDomainMarker(u32);

    acacia_ecs::impl_component!(ComponentDomainMarker);

    thread_local! {
        static TEARDOWN_DISPATCHES: Cell<usize> = const { Cell::new(0) };
        static ENTITY_DESTROYED_DISPATCHES: Cell<usize> = const { Cell::new(0) };
        static TEARDOWN_STORAGE: RefCell<Vec<(u64, Vec<u64>)>> = const { RefCell::new(Vec::new()) };
        static TEARDOWN_FIRST_STORAGE_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
        static TEARDOWN_LAST_STORAGE_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
        static PREFLIGHT_REFERENCE_ENTITY: Cell<Option<Entity>> = const { Cell::new(None) };
        static PREFLIGHT_REFERENCE_ID: Cell<Option<ReferenceId>> = const { Cell::new(None) };
    }

    unsafe extern "C" fn teardown_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = {
            let view = PacketView::decode_request(packet).expect("valid teardown request");
            let request = view.header();
            let controls = view
                .records::<DispatchControlRecord>(
                    request.records_offset,
                    request.record_count,
                    "test dispatch controls",
                )
                .expect("valid dispatch control records");
            for control in controls
                .iter()
                .filter(|control| control.control == ScriptDispatchControl::Destroy)
            {
                let entries = view
                    .records::<acacia_scripting_core::script_packet::DispatchLifecycleEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "test teardown entries",
                    )
                    .expect("valid teardown entries");
                for entry in entries {
                    if let Some(mut present) =
                        acacia_scripting_core::ffi::access::read_world(|world| {
                            let entity = Entity::from(FfiEntity(entry.entity_bits));
                            world
                                .get_resource::<ManagedScriptStore>()
                                .map(|store| {
                                    store
                                        .scripts_for_entity(entity)
                                        .map(|(script_type_id, _)| script_type_id.0)
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default()
                        })
                    {
                        present.sort_unstable();
                        TEARDOWN_STORAGE.with(|observed| {
                            observed.borrow_mut().push((entry.script_type_id, present));
                        });
                    }
                }
            }
            let destroyed = controls
                .iter()
                .filter(|control| control.control == ScriptDispatchControl::EntityDestroyed)
                .count();
            ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(count.get() + destroyed));
            request
        };
        TEARDOWN_DISPATCHES.with(|count| count.set(count.get() + 1));
        TEARDOWN_FIRST_STORAGE_EPOCH.with(|first| {
            if first.get().is_none() {
                first.set(Some(request.storage_epoch));
            }
        });
        TEARDOWN_LAST_STORAGE_EPOCH.with(|last| last.set(Some(request.storage_epoch)));
        packet.fill(0);
        PacketHeader {
            opcode: request.opcode,
            flags: PACKET_FLAG_RESPONSE,
            status: PacketStatus::Ok,
            used_bytes: PACKET_HEADER_BYTES as u32,
            required_bytes: PACKET_HEADER_BYTES as u32,
            record_count: 0,
            records_offset: 0,
            payload_offset: 0,
            payload_length: 0,
            request_id: request.request_id,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    fn exact_once_dispatch_scope(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        callback(world);
        true
    }

    struct Fixture {
        world: World,
        catalog: ScriptReplicationCatalog,
        client: EcsIrClientReplication,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    }

    impl Fixture {
        fn new() -> Self {
            Self::new_with_health_field("Health")
        }

        fn new_with_health_field(health_field: &str) -> Self {
            let mut entry = FieldBlobEntry {
                type_id: SCRIPT_TYPE_ID,
                layout_fingerprint: 0,
                network_schema_id: 0,
                type_aliases: Vec::new(),
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::replicated(true),
                    ecs_offset: 0,
                    name: health_field.to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: vec![DynamicFieldEntry {
                    kind: DynamicFieldKind::Scalar,
                    replication: ReplicationPolicy::replicated(false),
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_STRING,
                    name: "Name".to_owned(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                }],
                default_blob: vec![0; 4],
                dynamic_defaults: vec![DynamicFieldDefault {
                    name: "Name".to_owned(),
                    bytes: string_payload("default"),
                }],
            };
            entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
            entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();

            let mut types = ScriptTypeMap::new();
            types.register(
                ScriptTypeId(SCRIPT_TYPE_ID),
                "Game.Player".to_owned(),
                entry.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(ScriptTypeId(SCRIPT_TYPE_ID), 4, 4, 4);
            let field_map = FieldMapResource::from_entries(vec![entry]);
            let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

            let mut world = World::new();
            PendingScriptFields::register(&mut world);
            ScriptReferenceTable::register(&mut world);
            world.insert_resource(types);
            world.insert_resource(field_map);
            world.insert_resource(ManagedScriptStore::new());
            world.insert_resource(ScriptStorageEpoch::default());
            world.insert_resource(NetworkEntityMappings::new());

            Self {
                world,
                catalog,
                client: EcsIrClientReplication::default(),
                peer: ConnectionId(7),
                network_id: NetworkEntityId::new(9).unwrap(),
            }
        }

        fn snapshot_batch(&self, sequence: u64) -> EcsIrSnapshotBatch {
            self.snapshot_batch_with_health(sequence, 120, true)
        }

        fn snapshot_batch_with_health(
            &self,
            sequence: u64,
            health: i32,
            spawn: bool,
        ) -> EcsIrSnapshotBatch {
            let schema = self.catalog.record(SCRIPT_TYPE_ID).unwrap();
            let fields = schema
                .fields()
                .iter()
                .map(|field| {
                    let bytes = match field.storage() {
                        ScriptFieldStorage::Fixed => health.to_le_bytes().to_vec(),
                        ScriptFieldStorage::Dynamic => string_payload("Acacia"),
                    };
                    ScriptFieldRecord::try_new(
                        field.field_id().get(),
                        field.storage(),
                        field.predict(),
                        bytes,
                    )
                    .unwrap()
                })
                .collect();
            let snapshot = ScriptSnapshot::try_new(
                self.network_id,
                SCRIPT_TYPE_ID,
                schema.layout_id().get(),
                schema.network_schema_id().get(),
                fields,
                None,
            )
            .unwrap();
            EcsIrSnapshotBatch::new(
                NonZeroU64::new(sequence).unwrap(),
                if spawn {
                    vec![self.network_id]
                } else {
                    Vec::new()
                },
                Vec::new(),
                Vec::new(),
                vec![encode_script_snapshot(&snapshot).unwrap()],
            )
            .unwrap()
        }
    }

    struct RequiredFixture {
        world: World,
        catalog: ScriptReplicationCatalog,
        client: EcsIrClientReplication,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    }

    impl RequiredFixture {
        fn new() -> Self {
            let mut required = FieldBlobEntry {
                type_id: REQUIRED_SCRIPT_TYPE_ID,
                layout_fingerprint: 0,
                network_schema_id: 0,
                type_aliases: Vec::new(),
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::NONE,
                    ecs_offset: 0,
                    name: "LocalValue".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: vec![DynamicFieldEntry {
                    kind: DynamicFieldKind::Scalar,
                    replication: ReplicationPolicy::NONE,
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_STRING,
                    name: "LocalName".to_owned(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                }],
                default_blob: 41_i32.to_le_bytes().to_vec(),
                dynamic_defaults: vec![DynamicFieldDefault {
                    name: "LocalName".to_owned(),
                    bytes: string_payload("required-default"),
                }],
            };
            required.layout_fingerprint = canonical_script_layout_fingerprint(&required).unwrap();
            required.network_schema_id = canonical_network_schema_id(&required).unwrap();
            let mut dependent = FieldBlobEntry {
                type_id: DEPENDENT_SCRIPT_TYPE_ID,
                layout_fingerprint: 0,
                network_schema_id: 0,
                type_aliases: Vec::new(),
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::replicated(true),
                    ecs_offset: 0,
                    name: "Health".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 4],
                dynamic_defaults: Vec::new(),
            };
            dependent.layout_fingerprint = canonical_script_layout_fingerprint(&dependent).unwrap();
            dependent.network_schema_id = canonical_network_schema_id(&dependent).unwrap();
            let mut local_root = FieldBlobEntry {
                type_id: LOCAL_ROOT_SCRIPT_TYPE_ID,
                layout_fingerprint: 0,
                network_schema_id: 0,
                type_aliases: Vec::new(),
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::NONE,
                    ecs_offset: 0,
                    name: "LocalRootValue".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: 17_i32.to_le_bytes().to_vec(),
                dynamic_defaults: Vec::new(),
            };
            local_root.layout_fingerprint =
                canonical_script_layout_fingerprint(&local_root).unwrap();
            local_root.network_schema_id = canonical_network_schema_id(&local_root).unwrap();

            let mut types = ScriptTypeMap::new();
            types.register(
                ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID),
                "Game.Required".to_owned(),
                required.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), 4, 4, 4);
            types.register(
                ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID),
                "Game.Dependent".to_owned(),
                dependent.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), 4, 4, 4);
            types.register(
                ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID),
                "Game.LocalRoot".to_owned(),
                local_root.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID), 4, 4, 4);
            types.set_required_components(
                ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID),
                vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
            );
            types.set_required_components(
                ScriptTypeId(LOCAL_ROOT_SCRIPT_TYPE_ID),
                vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
            );
            let field_map = FieldMapResource::from_entries(vec![required, dependent, local_root]);
            let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();

            let mut world = World::new();
            world.register_clonable_component::<ComponentDomainMarker>("ComponentDomainMarker");
            PendingScriptFields::register(&mut world);
            ScriptReferenceTable::register(&mut world);
            world.insert_resource(types);
            world.insert_resource(field_map);
            world.insert_resource(ManagedScriptStore::new());
            world.insert_resource(ScriptStorageEpoch::default());
            world.insert_resource(NetworkEntityMappings::new());
            Self {
                world,
                catalog,
                client: EcsIrClientReplication::default(),
                peer: ConnectionId(8),
                network_id: NetworkEntityId::new(19).unwrap(),
            }
        }

        fn dependent_batch(&self, sequence: u64) -> EcsIrSnapshotBatch {
            let schema = self.catalog.record(DEPENDENT_SCRIPT_TYPE_ID).unwrap();
            let fields = vec![ScriptFieldRecord::try_new(
                schema.fields()[0].field_id().get(),
                schema.fields()[0].storage(),
                schema.fields()[0].predict(),
                77_i32.to_le_bytes().to_vec(),
            )
            .unwrap()];
            let snapshot = ScriptSnapshot::try_new(
                self.network_id,
                DEPENDENT_SCRIPT_TYPE_ID,
                schema.layout_id().get(),
                schema.network_schema_id().get(),
                fields,
                None,
            )
            .unwrap();
            EcsIrSnapshotBatch::new(
                NonZeroU64::new(sequence).unwrap(),
                vec![self.network_id],
                Vec::new(),
                Vec::new(),
                vec![encode_script_snapshot(&snapshot).unwrap()],
            )
            .unwrap()
        }

        fn install_local_required_entity(&mut self) -> Entity {
            let entity = self.world.spawn();
            self.world.add_component(entity, ComponentDomainMarker(91));
            insert_managed_script(
                &mut self.world,
                entity,
                REQUIRED_SCRIPT_TYPE_ID,
                303_i32.to_le_bytes().to_vec(),
                GCHandle(0),
            );
            let mut pending = PendingScriptFields::default();
            pending.insert_existing_native("Game.Required".to_owned());
            self.world.add_component(entity, pending);
            let mut dynamic = DynamicScriptFields::default();
            dynamic.set(
                REQUIRED_SCRIPT_TYPE_ID,
                "LocalName".to_owned(),
                DynamicFieldValue::binary(string_payload("local-value")),
            );
            *self
                .world
                .resource_mut::<ManagedScriptStore>()
                .dynamic_fields_mut(entity)
                .unwrap() = dynamic;
            self.world
                .resource_mut::<NetworkEntityMappings>()
                .insert(
                    self.peer,
                    self.network_id,
                    entity,
                    InboundEntityDomain::Components,
                )
                .unwrap();
            entity
        }

        fn attach_local_root(&mut self, entity: Entity) {
            insert_managed_script(
                &mut self.world,
                entity,
                LOCAL_ROOT_SCRIPT_TYPE_ID,
                808_i32.to_le_bytes().to_vec(),
                GCHandle(0),
            );
            let mut pending = self
                .world
                .get_component::<PendingScriptFields>(entity)
                .cloned()
                .unwrap_or_default();
            pending.insert_existing_native("Game.LocalRoot".to_owned());
            self.world.add_component(entity, pending);
        }

        fn attach_local_dependent(&mut self, entity: Entity) {
            insert_managed_script(
                &mut self.world,
                entity,
                DEPENDENT_SCRIPT_TYPE_ID,
                909_i32.to_le_bytes().to_vec(),
                GCHandle(0),
            );
            let mut pending = self
                .world
                .get_component::<PendingScriptFields>(entity)
                .cloned()
                .unwrap_or_default();
            pending.insert_existing_native("Game.Dependent".to_owned());
            self.world.add_component(entity, pending);
        }
    }

    struct ReferenceFixture {
        world: World,
        catalog: ScriptReplicationCatalog,
        client: EcsIrClientReplication,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        source: ScriptReferenceTable,
        source_id: ReferenceId,
        reference_schema: Arc<ReferenceSchema>,
    }

    impl ReferenceFixture {
        fn new() -> Self {
            fn script_entry(type_id: u64) -> FieldBlobEntry {
                FieldBlobEntry {
                    type_id,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    type_aliases: Vec::new(),
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry {
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        replication: ReplicationPolicy::replicated(false),
                        ecs_offset: 0,
                        name: "Root".to_owned(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                }
            }
            let reference = ReferenceTypeEntry {
                full_name: "Game.SharedReference".to_owned(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    type_id: REFERENCE_TYPE_ID,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    type_aliases: Vec::new(),
                    blob_size: 4,
                    blob_alignment: 4,
                    fields: vec![FieldEntry {
                        type_tag: DYNAMIC_TAG_I32,
                        replication: ReplicationPolicy::NONE,
                        ecs_offset: 0,
                        name: "Value".to_owned(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: 5_i32.to_le_bytes().to_vec(),
                    dynamic_defaults: Vec::new(),
                },
            };
            let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
                script_types: vec![
                    script_entry(REFERENCE_SCRIPT_A),
                    script_entry(REFERENCE_SCRIPT_B),
                ],
                reference_types: vec![reference],
                reference_contracts: vec![ReferenceContract {
                    declared_type: "Game.SharedReference".to_owned(),
                    implementers: vec![ReferenceImplementer {
                        full_name: "Game.SharedReference".to_owned(),
                        type_id: REFERENCE_TYPE_ID,
                    }],
                }],
                reference_bindings: vec![
                    ReferenceBinding {
                        owner_kind: SerializedTypeOwnerKind::Script,
                        owner_type_id: REFERENCE_SCRIPT_A,
                        field_name: "Root".to_owned(),
                        role: ReferenceFieldRole::Fixed,
                        contract_id: ReferenceContractId(0),
                    },
                    ReferenceBinding {
                        owner_kind: SerializedTypeOwnerKind::Script,
                        owner_type_id: REFERENCE_SCRIPT_B,
                        field_name: "Root".to_owned(),
                        role: ReferenceFieldRole::Fixed,
                        contract_id: ReferenceContractId(0),
                    },
                ],
            })
            .unwrap();
            let entries = metadata.script_types.clone();
            let field_map = FieldMapResource::from_metadata(metadata);
            let reference_schema = field_map.reference_schema();
            let mut types = ScriptTypeMap::new();
            for (entry, name) in [
                (&entries[0], "Game.ReferenceA"),
                (&entries[1], "Game.ReferenceB"),
            ] {
                types.register(
                    ScriptTypeId(entry.type_id),
                    name.to_owned(),
                    entry.layout_fingerprint,
                    CallbackMask::NONE,
                );
                types.register_field_blob(ScriptTypeId(entry.type_id), 8, 8, 8);
            }
            let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();
            let mut world = World::new();
            world.register_clonable_component::<ComponentDomainMarker>("ComponentDomainMarker");
            PendingScriptFields::register(&mut world);
            ScriptReferenceTable::register(&mut world);
            world.insert_resource(types);
            world.insert_resource(field_map);
            world.insert_resource(ManagedScriptStore::new());
            world.insert_resource(ScriptStorageEpoch::default());
            world.insert_resource(NetworkEntityMappings::new());
            let mut source = ScriptReferenceTable::new(Arc::clone(&reference_schema));
            let source_id = source.create(REFERENCE_TYPE_ID).unwrap();
            Self {
                world,
                catalog,
                client: EcsIrClientReplication::default(),
                peer: ConnectionId(12),
                network_id: NetworkEntityId::new(29).unwrap(),
                source,
                source_id,
                reference_schema,
            }
        }

        fn batch(&self, sequence: u64, scripts: &[u64], spawn: bool) -> EcsIrSnapshotBatch {
            let mut snapshots = Vec::with_capacity(scripts.len());
            for script_type_id in scripts {
                let schema = self.catalog.record(*script_type_id).unwrap();
                let fields = vec![ScriptFieldRecord::try_new(
                    schema.fields()[0].field_id().get(),
                    schema.fields()[0].storage(),
                    schema.fields()[0].predict(),
                    self.source_id.get().to_le_bytes().to_vec(),
                )
                .unwrap()];
                let detached = detach_script_reference_fields(
                    schema,
                    &fields,
                    &self.reference_schema,
                    &self.source,
                    |_| NetworkReferenceId::new(700),
                )
                .unwrap();
                let snapshot = extract_script_snapshot(
                    &self.catalog,
                    self.network_id,
                    *script_type_id,
                    Some(&self.source_id.get().to_le_bytes()),
                    None,
                    Some(detached),
                )
                .unwrap();
                snapshots.push(encode_script_snapshot(&snapshot).unwrap());
            }
            EcsIrSnapshotBatch::new(
                NonZeroU64::new(sequence).unwrap(),
                if spawn {
                    vec![self.network_id]
                } else {
                    Vec::new()
                },
                Vec::new(),
                Vec::new(),
                snapshots,
            )
            .unwrap()
        }

        fn local_rid(&self, entity: Entity, script_type_id: u64) -> ReferenceId {
            let bytes = managed_fixed_fields(&self.world, entity, script_type_id);
            ReferenceId::new(u64::from_le_bytes(bytes.try_into().unwrap())).unwrap()
        }

        fn install_local_reference_entity(&mut self) -> (Entity, ReferenceId) {
            let entity = self.world.spawn();
            self.world.add_component(entity, ComponentDomainMarker(73));
            let mut table = ScriptReferenceTable::new(Arc::clone(&self.reference_schema));
            table.bind_entity(entity).unwrap();
            let local_id = table.create(REFERENCE_TYPE_ID).unwrap();
            self.world.add_component(entity, table);
            insert_managed_script(
                &mut self.world,
                entity,
                REFERENCE_SCRIPT_A,
                local_id.get().to_le_bytes().to_vec(),
                GCHandle(0),
            );
            let mut pending = PendingScriptFields::default();
            pending.insert_existing_native("Game.ReferenceA".to_owned());
            self.world.add_component(entity, pending);
            self.world
                .resource_mut::<NetworkEntityMappings>()
                .insert(
                    self.peer,
                    self.network_id,
                    entity,
                    InboundEntityDomain::Components,
                )
                .unwrap();
            (entity, local_id)
        }

        fn install_managed_lifecycle(&mut self) -> Entity {
            TEARDOWN_DISPATCHES.with(|count| count.set(0));
            ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(0));
            TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
            TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
            self.world.insert_resource(ScriptDispatcher {
                dispatch_packet: Some(teardown_dispatch),
            });
            self.world.insert_resource(ScriptStorageEpoch::default());
            self.world
                .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
            let entity = self
                .world
                .resource::<NetworkEntityMappings>()
                .resolve(self.peer, self.network_id)
                .unwrap();
            let local_id = self.local_rid(entity, REFERENCE_SCRIPT_A);
            self.world
                .get_component_mut::<ScriptReferenceTable>(entity)
                .unwrap()
                .try_install_gc_handle(local_id, GCHandle(0xbeef))
                .unwrap();
            let slot = ScriptSlot::new(
                GCHandle(0xcafe),
                super::entity_bits(entity),
                CallbackMask::NONE,
            );
            self.world
                .resource_mut::<ManagedScriptStore>()
                .adopt_neutralized(entity, ScriptTypeId(REFERENCE_SCRIPT_A), slot, 8)
                .unwrap();
            entity
        }
    }

    fn string_payload(value: &str) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(4 + value.len());
        bytes.extend_from_slice(&(value.len() as i32).to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
        bytes
    }

    fn insert_managed_script(
        world: &mut World,
        entity: Entity,
        script_type_id: u64,
        fixed_fields: Vec<u8>,
        gc_handle: GCHandle,
    ) {
        let callback_mask = world
            .resource::<ScriptTypeMap>()
            .callback_mask(ScriptTypeId(script_type_id))
            .unwrap();
        let fixed_size = fixed_fields.len();
        let slot = ScriptSlot::new(gc_handle, super::entity_bits(entity), callback_mask);
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId(script_type_id),
                ManagedScriptEntry::new(slot, fixed_fields),
                fixed_size,
            )
            .unwrap();
    }

    fn managed_fixed_fields(world: &World, entity: Entity, script_type_id: u64) -> Vec<u8> {
        world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(script_type_id))
            .unwrap()
            .fixed_fields()
            .to_vec()
    }

    fn has_managed_script(world: &World, entity: Entity, script_type_id: u64) -> bool {
        world
            .resource::<ManagedScriptStore>()
            .contains(entity, ScriptTypeId(script_type_id))
    }

    #[test]
    fn sequence_is_strict_and_replays_are_terminal() {
        let peer = ConnectionId(4);
        let mut client = EcsIrClientReplication::default();
        assert!(matches!(
            client.validate_sequence(peer, NonZeroU64::new(2).unwrap()),
            Err(EcsIrClientApplyError::SequenceGap { .. })
        ));
        client.last_applied.insert(peer, NonZeroU64::MIN);
        assert!(matches!(
            client.validate_sequence(peer, NonZeroU64::MIN),
            Err(EcsIrClientApplyError::SequenceReplay { .. })
        ));
        assert!(client
            .validate_sequence(peer, NonZeroU64::new(2).unwrap())
            .is_ok());
    }

    #[test]
    fn aggregate_reference_budget_rejects_limit_then_releases_and_reuses_capacity() {
        assert!(matches!(
            project_reference_mapping_count(
                MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
                [(0, 1)],
            ),
            Err(EcsIrClientApplyError::ReferenceMappingLimit {
                limit: MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
                actual,
            }) if actual == MAX_ECS_IR_CLIENT_NETWORK_REFERENCES + 1
        ));
        let released =
            project_reference_mapping_count(MAX_ECS_IR_CLIENT_NETWORK_REFERENCES, [(32, 0)])
                .unwrap();
        assert_eq!(released, MAX_ECS_IR_CLIENT_NETWORK_REFERENCES - 32);
        let reused = project_reference_mapping_count(released, [(0, 32)]).unwrap();
        assert_eq!(reused, MAX_ECS_IR_CLIENT_NETWORK_REFERENCES);
    }

    #[test]
    fn aggregate_owned_script_budget_is_checked_with_release_reuse() {
        assert!(matches!(
            project_owned_script_count(MAX_ECS_IR_CLIENT_OWNED_SCRIPTS, [(0, 1)]),
            Err(EcsIrClientApplyError::OwnedScriptLimit {
                limit: MAX_ECS_IR_CLIENT_OWNED_SCRIPTS,
                actual,
            }) if actual == MAX_ECS_IR_CLIENT_OWNED_SCRIPTS + 1
        ));
        let released =
            project_owned_script_count(MAX_ECS_IR_CLIENT_OWNED_SCRIPTS, [(64, 0)]).unwrap();
        assert_eq!(released, MAX_ECS_IR_CLIENT_OWNED_SCRIPTS - 64);
        assert_eq!(
            project_owned_script_count(released, [(0, 64)]).unwrap(),
            MAX_ECS_IR_CLIENT_OWNED_SCRIPTS
        );
    }

    #[test]
    fn reference_count_divergence_rejects_before_world_or_client_mutation() {
        let mut fixture = ReferenceFixture::new();
        fixture.client.reference_mapping_count = MAX_ECS_IR_CLIENT_NETWORK_REFERENCES;
        let batch = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::CommitInvariant(
                "client reference mapping count diverged"
            ))
        ));
        assert_eq!(
            fixture.client.reference_mapping_count,
            MAX_ECS_IR_CLIENT_NETWORK_REFERENCES
        );
        assert!(fixture.client.reference_mappings.is_empty());
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
    }

    #[test]
    fn compiled_schema_cache_invalidates_for_same_revision_different_digest() {
        let mut first = Fixture::new_with_health_field("Health");
        let mut second = Fixture::new_with_health_field("Armor");
        second.peer = ConnectionId(70);
        second.network_id = NetworkEntityId::new(71).unwrap();
        assert_eq!(
            first.catalog.registration_revision(),
            second.catalog.registration_revision()
        );
        assert_ne!(
            first.catalog.schema().digest(),
            second.catalog.schema().digest()
        );
        let mut client = EcsIrClientReplication::default();
        let first_batch = first.snapshot_batch(1);
        client
            .apply_snapshot(&mut first.world, first.peer, &first.catalog, &first_batch)
            .unwrap();
        let first_key = client.schema.as_ref().unwrap().key;
        let second_batch = second.snapshot_batch(1);
        client
            .apply_snapshot(
                &mut second.world,
                second.peer,
                &second.catalog,
                &second_batch,
            )
            .unwrap();
        let second_key = client.schema.as_ref().unwrap().key;
        assert_eq!(
            first_key.registration_revision,
            second_key.registration_revision
        );
        assert_ne!(first_key.schema_digest, second_key.schema_digest);
    }

    #[test]
    fn failed_batch_does_not_publish_compiled_schema() {
        let mut fixture = Fixture::new();
        let batch = fixture.snapshot_batch_with_health(1, 120, false);

        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::UnknownNetworkEntity(network_id))
                if network_id == fixture.network_id
        ));
        assert!(fixture.client.schema.is_none());
        assert!(fixture.client.known_peers.is_empty());
        assert!(fixture.client.last_applied.is_empty());
        assert!(fixture.client.script_ownership.is_empty());
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
    }

    #[test]
    fn required_component_change_advances_revision_and_rebuilds_client_plan() {
        let mut fixture = RequiredFixture::new();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let first_key = fixture.client.schema.as_ref().unwrap().key;
        fixture
            .world
            .resource_mut::<ScriptTypeMap>()
            .set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
        let next_catalog = discover_script_replication_catalog(
            fixture.world.resource::<FieldMapResource>(),
            fixture.world.resource::<ScriptTypeMap>(),
        )
        .unwrap();
        assert_eq!(
            next_catalog.registration_revision(),
            first_key.registration_revision + 1
        );
        let empty = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &next_catalog, &empty)
            .unwrap();
        let schema = fixture.client.schema.as_ref().unwrap();
        assert_eq!(
            schema.key.registration_revision,
            first_key.registration_revision + 1
        );
        assert!(schema.requirements.requirements[&DEPENDENT_SCRIPT_TYPE_ID].is_empty());
    }

    #[test]
    fn snapshot_materializes_managed_placeholder_storage() {
        let mut fixture = Fixture::new();
        let initial_storage_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        let batch = fixture.snapshot_batch(1);
        let ack = fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
        assert_eq!(ack.sequence(), NonZeroU64::MIN);

        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let entry = fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        assert_eq!(entry.slot().gc_handle, 0);
        assert_eq!(entry.fixed_fields(), 120_i32.to_le_bytes());
        assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > initial_storage_epoch);
        assert_eq!(
            fixture
                .world
                .resource::<ManagedScriptStore>()
                .dynamic_fields(entity)
                .unwrap()
                .get(SCRIPT_TYPE_ID, "Name")
                .unwrap()
                .bytes,
            string_payload("Acacia")
        );
        assert_eq!(
            fixture
                .world
                .get_component::<PendingScriptFields>(entity)
                .unwrap()
                .origin("Game.Player"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
    }

    #[test]
    fn snapshot_update_preserves_live_attachment_and_publishes_owner_resync() {
        let mut fixture = Fixture::new();
        let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        let initial = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let live_slot = ScriptSlot::new(
            GCHandle(0xcafe),
            super::entity_bits(entity),
            CallbackMask::NONE,
        );
        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, ScriptTypeId(SCRIPT_TYPE_ID), live_slot, 4)
            .unwrap();
        let attachment_identity = fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap()
            .attachment_identity();
        let packet_layout_id = fixture
            .world
            .resource::<FieldMapResource>()
            .script_packet_layout_id(SCRIPT_TYPE_ID)
            .unwrap();
        let expected_owner = OwnerKey::script(
            entity_bits(entity),
            SCRIPT_TYPE_ID,
            packet_layout_id,
            attachment_identity,
        )
        .unwrap();
        let first_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        assert_ne!(first_epoch, initial_epoch);

        fixture
            .world
            .resource_mut::<ScriptMutationJournal>()
            .clear();
        let no_storage_change = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &no_storage_change,
            )
            .unwrap();
        assert_eq!(
            fixture.world.resource::<ScriptStorageEpoch>().get(),
            first_epoch
        );
        assert!(fixture.world.resource::<ScriptMutationJournal>().is_empty());

        let update = fixture.snapshot_batch_with_health(3, 121, false);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
            .unwrap();

        let entry = fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        assert_eq!(entry.slot().gc_handle, 0xcafe);
        assert_eq!(entry.attachment_identity(), attachment_identity);
        assert_eq!(entry.fixed_fields(), 121_i32.to_le_bytes());
        assert_ne!(
            fixture.world.resource::<ScriptStorageEpoch>().get(),
            first_epoch
        );
        assert_eq!(
            fixture
                .world
                .resource::<ScriptMutationJournal>()
                .read()
                .owner_resyncs,
            vec![expected_owner]
        );
    }

    #[test]
    fn component_hooks_flush_after_mapping_and_storage_publication() {
        let mut fixture = Fixture::new();
        let peer = fixture.peer;
        let network_id = fixture.network_id;
        let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        let observed = Arc::new(AtomicBool::new(false));
        let hook_observed = Arc::clone(&observed);
        fixture.world.on_add(
            ComponentTypeId::of::<PendingScriptFields>(),
            ComponentHook {
                label: "ecs_ir_storage_publication",
                callback: Arc::new(move |world, entity| {
                    assert_eq!(
                        world
                            .resource::<NetworkEntityMappings>()
                            .resolve(peer, network_id),
                        Some(entity)
                    );
                    assert_ne!(world.resource::<ScriptStorageEpoch>().get(), initial_epoch);
                    hook_observed.store(true, Ordering::SeqCst);
                }),
            },
        );

        let batch = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
        assert!(observed.load(Ordering::SeqCst));
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }

    #[test]
    fn malformed_snapshot_is_atomic_and_peer_cleanup_despawns_replica() {
        let mut fixture = Fixture::new();
        let malformed = EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            vec![fixture.network_id],
            Vec::new(),
            Vec::new(),
            vec![b"bad".to_vec()],
        )
        .unwrap();
        assert!(fixture
            .client
            .apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &malformed,
            )
            .is_err());
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
        assert_eq!(fixture.client.last_applied(fixture.peer), None);

        let valid = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &valid)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        assert_eq!(
            fixture
                .client
                .clear_peer(&mut fixture.world, fixture.peer)
                .unwrap(),
            1
        );
        assert!(!fixture.world.is_alive(entity));
        assert_eq!(fixture.client.last_applied(fixture.peer), None);
    }

    #[test]
    fn script_removal_clears_native_storage_and_pending_attach_intent() {
        let mut fixture = Fixture::new();
        let initial = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let removal = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            vec![EcsIrScriptKey::new(fixture.network_id, SCRIPT_TYPE_ID).unwrap()],
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal)
            .unwrap();
        assert!(!has_managed_script(&fixture.world, entity, SCRIPT_TYPE_ID));
        assert!(fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .is_none());
        assert!(fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .is_none());
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &removal,
            ),
            Err(EcsIrClientApplyError::SequenceReplay { .. })
        ));
    }

    #[test]
    fn incoming_dependent_stages_nonreplicated_requirement_with_defaults() {
        let mut fixture = RequiredFixture::new();
        let batch = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let pending = fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap();
        assert_eq!(
            pending.origin("Game.Required"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(
            pending.origin("Game.Dependent"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(
            managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
            41_i32.to_le_bytes()
        );
    }

    #[test]
    fn automatic_prerequisite_cannot_be_removed_as_a_direct_network_script() {
        let mut fixture = RequiredFixture::new();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let removal = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            vec![EcsIrScriptKey::new(fixture.network_id, REQUIRED_SCRIPT_TYPE_ID).unwrap()],
            Vec::new(),
        )
        .unwrap();
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &removal,
            ),
            Err(EcsIrClientApplyError::UnownedScriptRemoval {
                entity,
                script_type_id: REQUIRED_SCRIPT_TYPE_ID,
            }) if entity == fixture.network_id
        ));
        assert!(fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap()
            .origin("Game.Required")
            .is_some());
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }

    #[test]
    fn removing_direct_script_prunes_orphaned_automatic_requirements() {
        let mut fixture = RequiredFixture::new();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
        assert_eq!(ownership.direct, BTreeSet::from([DEPENDENT_SCRIPT_TYPE_ID]));
        assert_eq!(
            ownership.automatic,
            BTreeSet::from([REQUIRED_SCRIPT_TYPE_ID])
        );
        fixture.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch),
        });
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
        for (script_type_id, gc_handle) in [
            (REQUIRED_SCRIPT_TYPE_ID, 0xc001),
            (DEPENDENT_SCRIPT_TYPE_ID, 0xc002),
        ] {
            let slot = ScriptSlot::new(
                GCHandle(gc_handle),
                super::entity_bits(entity),
                CallbackMask::NONE,
            );
            assert!(fixture
                .world
                .resource_mut::<ManagedScriptStore>()
                .adopt_neutralized(entity, ScriptTypeId(script_type_id), slot, 4)
                .unwrap());
        }
        TEARDOWN_STORAGE.with(|observed| observed.borrow_mut().clear());
        acacia_scripting_core::ffi::world_ptr::set_world_ptr(&mut fixture.world as *mut World);

        let removal = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            vec![EcsIrScriptKey::new(fixture.network_id, DEPENDENT_SCRIPT_TYPE_ID).unwrap()],
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal)
            .unwrap();
        acacia_scripting_core::ffi::world_ptr::clear_world_ptr();
        TEARDOWN_STORAGE.with(|observed| {
            assert_eq!(
                observed.borrow().as_slice(),
                [
                    (
                        DEPENDENT_SCRIPT_TYPE_ID,
                        vec![REQUIRED_SCRIPT_TYPE_ID, DEPENDENT_SCRIPT_TYPE_ID],
                    ),
                    (REQUIRED_SCRIPT_TYPE_ID, vec![REQUIRED_SCRIPT_TYPE_ID]),
                ]
            );
        });
        assert!(!has_managed_script(
            &fixture.world,
            entity,
            REQUIRED_SCRIPT_TYPE_ID
        ));
        assert!(fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .is_none());
        assert!(fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .is_none());
        assert_eq!(fixture.client.owned_script_count, 0);
        assert_eq!(
            fixture.client.script_ownership[&fixture.peer][&fixture.network_id],
            ScriptOwnership::default()
        );
    }

    #[test]
    fn local_requirement_root_demotes_automatic_script_before_direct_removal() {
        let mut fixture = RequiredFixture::new();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture.attach_local_root(entity);
        let removal = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            Vec::new(),
            vec![EcsIrScriptKey::new(fixture.network_id, DEPENDENT_SCRIPT_TYPE_ID).unwrap()],
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal)
            .unwrap();
        let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
        assert_eq!(ownership, &ScriptOwnership::default());
        assert!(has_managed_script(
            &fixture.world,
            entity,
            REQUIRED_SCRIPT_TYPE_ID
        ));
        assert!(has_managed_script(
            &fixture.world,
            entity,
            LOCAL_ROOT_SCRIPT_TYPE_ID
        ));
        let pending = fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap();
        assert_eq!(
            pending.origin("Game.Required"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(
            pending.origin("Game.LocalRoot"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert!(pending.origin("Game.Dependent").is_none());
    }

    #[test]
    fn clear_peer_preserves_local_requirement_storage_and_dynamic_values() {
        let mut fixture = RequiredFixture::new();
        let entity = fixture.install_local_required_entity();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
        assert_eq!(ownership.direct, BTreeSet::from([DEPENDENT_SCRIPT_TYPE_ID]));
        assert!(ownership.automatic.is_empty());

        assert_eq!(
            fixture
                .client
                .clear_peer(&mut fixture.world, fixture.peer)
                .unwrap(),
            1
        );
        assert!(fixture.world.is_alive(entity));
        assert_eq!(
            fixture.world.get_component::<ComponentDomainMarker>(entity),
            Some(&ComponentDomainMarker(91))
        );
        assert_eq!(
            managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
            303_i32.to_le_bytes()
        );
        assert_eq!(
            fixture
                .world
                .resource::<ManagedScriptStore>()
                .dynamic_fields(entity)
                .unwrap()
                .get(REQUIRED_SCRIPT_TYPE_ID, "LocalName")
                .unwrap()
                .bytes,
            string_payload("local-value")
        );
        let pending = fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap();
        assert_eq!(
            pending.origin("Game.Required"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert!(pending.origin("Game.Dependent").is_none());
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .inbound_state(
                    fixture.peer,
                    fixture.network_id,
                    InboundEntityDomain::Components,
                ),
            Ok(Some(InboundEntityLeaseState::Active))
        );
    }

    #[test]
    fn reset_preserves_local_script_state_on_shared_physical_entities() {
        let mut fixture = RequiredFixture::new();
        let entity = fixture.install_local_required_entity();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
        assert!(fixture.world.is_alive(entity));
        assert!(has_managed_script(
            &fixture.world,
            entity,
            REQUIRED_SCRIPT_TYPE_ID
        ));
        assert_eq!(
            fixture
                .world
                .resource::<ManagedScriptStore>()
                .dynamic_fields(entity)
                .unwrap()
                .get(REQUIRED_SCRIPT_TYPE_ID, "LocalName")
                .unwrap()
                .bytes,
            string_payload("local-value")
        );
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .inbound_state(
                    fixture.peer,
                    fixture.network_id,
                    InboundEntityDomain::Components,
                ),
            Ok(Some(InboundEntityLeaseState::Active))
        );
    }

    #[test]
    fn incoming_direct_script_rejects_preexisting_local_storage_atomically() {
        let mut fixture = RequiredFixture::new();
        let entity = fixture.install_local_required_entity();
        fixture.attach_local_dependent(entity);
        let batch = fixture.dependent_batch(1);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::LocalScriptCollision {
                entity: collision_entity,
                script_type_id: DEPENDENT_SCRIPT_TYPE_ID,
            }) if collision_entity == fixture.network_id
        ));
        assert!(fixture.world.is_alive(entity));
        assert_eq!(fixture.client.last_applied(fixture.peer), None);
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
            Ok(None)
        );
        assert_eq!(
            managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
            303_i32.to_le_bytes()
        );
        assert_eq!(
            managed_fixed_fields(&fixture.world, entity, DEPENDENT_SCRIPT_TYPE_ID),
            909_i32.to_le_bytes()
        );
    }

    #[test]
    fn final_physical_despawn_tears_down_retained_local_script_once() {
        let mut fixture = RequiredFixture::new();
        let entity = fixture.install_local_required_entity();
        let initial = fixture.dependent_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let release = fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(
                fixture.peer,
                fixture.network_id,
                InboundEntityDomain::Components,
            )
            .unwrap();
        assert!(!release.physical_removed);
        TEARDOWN_DISPATCHES.with(|count| count.set(0));
        ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(0));
        TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        fixture.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch),
        });
        fixture.world.insert_resource(ScriptStorageEpoch::default());
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
        let slot = ScriptSlot::new(
            GCHandle(0xabc1),
            super::entity_bits(entity),
            CallbackMask::NONE,
        );
        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), slot, 4)
            .unwrap();
        let despawn = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            vec![fixture.network_id],
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &despawn)
            .unwrap();
        assert!(!fixture.world.is_alive(entity));
        assert!(!has_managed_script(
            &fixture.world,
            entity,
            REQUIRED_SCRIPT_TYPE_ID
        ));
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
        ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
        let teardown_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
        assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > teardown_epoch);
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
    }

    #[test]
    fn postcommit_epoch_supersedes_teardown_cache_before_the_next_managed_crossing() {
        fn encoded_snapshot(
            catalog: &ScriptReplicationCatalog,
            network_id: NetworkEntityId,
            health: i32,
        ) -> Vec<u8> {
            let schema = catalog.record(SCRIPT_TYPE_ID).unwrap();
            let fields = schema
                .fields()
                .iter()
                .map(|field| {
                    let bytes = match field.storage() {
                        ScriptFieldStorage::Fixed => health.to_le_bytes().to_vec(),
                        ScriptFieldStorage::Dynamic => string_payload("Acacia"),
                    };
                    ScriptFieldRecord::try_new(
                        field.field_id().get(),
                        field.storage(),
                        field.predict(),
                        bytes,
                    )
                    .unwrap()
                })
                .collect();
            let snapshot = ScriptSnapshot::try_new(
                network_id,
                SCRIPT_TYPE_ID,
                schema.layout_id().get(),
                schema.network_schema_id().get(),
                fields,
                None,
            )
            .unwrap();
            encode_script_snapshot(&snapshot).unwrap()
        }

        let mut fixture = Fixture::new();
        let despawned_id = fixture.network_id;
        let updated_id = NetworkEntityId::new(despawned_id.get() + 1).unwrap();
        let initial = EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            vec![despawned_id, updated_id],
            Vec::new(),
            Vec::new(),
            vec![
                encoded_snapshot(&fixture.catalog, despawned_id, 1),
                encoded_snapshot(&fixture.catalog, updated_id, 10),
            ],
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let despawned = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, despawned_id)
            .unwrap();
        let updated = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, updated_id)
            .unwrap();
        let slot = ScriptSlot::new(GCHandle(0xabc2), entity_bits(despawned), CallbackMask::NONE);
        fixture
            .world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(despawned, ScriptTypeId(SCRIPT_TYPE_ID), slot, 4)
            .unwrap();
        TEARDOWN_DISPATCHES.with(|count| count.set(0));
        TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
        fixture.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch),
        });
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));

        let update = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            vec![despawned_id],
            Vec::new(),
            vec![encoded_snapshot(&fixture.catalog, updated_id, 20)],
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
            .unwrap();

        assert!(!fixture.world.is_alive(despawned));
        let fixed = managed_fixed_fields(&fixture.world, updated, SCRIPT_TYPE_ID);
        assert_eq!(i32::from_le_bytes(fixed.try_into().unwrap()), 20);
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
        let teardown_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
        let postcommit_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        assert!(postcommit_epoch > teardown_epoch);

        assert!(acacia_scripting_core::managed_dispatch::dispatch_controls(
            &mut fixture.world,
            &[
                acacia_scripting_core::managed_dispatch::DispatchControlBatch::Empty(
                    acacia_scripting_core::script_packet::ScriptDispatchControl::PumpEvents,
                )
            ],
        ));
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
        let next_crossing_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
        assert!(next_crossing_epoch >= postcommit_epoch);
        assert!(next_crossing_epoch > teardown_epoch);
        assert_eq!(
            next_crossing_epoch,
            fixture.world.resource::<ScriptStorageEpoch>().get()
        );
    }

    #[test]
    fn required_script_cycle_is_rejected_before_world_mutation() {
        let mut fixture = RequiredFixture::new();
        {
            let types = fixture.world.resource_mut::<ScriptTypeMap>();
            types.set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
            types.set_required_components(
                ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID),
                vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
            );
        }
        let catalog = discover_script_replication_catalog(
            fixture.world.resource::<FieldMapResource>(),
            fixture.world.resource::<ScriptTypeMap>(),
        )
        .unwrap();
        let batch = fixture.dependent_batch(1);
        assert!(matches!(
            fixture
                .client
                .apply_snapshot(&mut fixture.world, fixture.peer, &catalog, &batch,),
            Err(EcsIrClientApplyError::RequiredScriptCycle { .. })
        ));
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
        assert_eq!(fixture.client.last_applied(fixture.peer), None);
    }

    #[test]
    fn unknown_required_script_is_rejected_before_world_mutation() {
        let mut fixture = RequiredFixture::new();
        let unknown = ScriptTypeId(0xdead_beef_dead_beef);
        {
            let types = fixture.world.resource_mut::<ScriptTypeMap>();
            types.set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
            types.set_required_components(ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), vec![unknown]);
        }
        let catalog = discover_script_replication_catalog(
            fixture.world.resource::<FieldMapResource>(),
            fixture.world.resource::<ScriptTypeMap>(),
        )
        .unwrap();
        let batch = fixture.dependent_batch(1);
        assert!(matches!(
            fixture
                .client
                .apply_snapshot(&mut fixture.world, fixture.peer, &catalog, &batch,),
            Err(EcsIrClientApplyError::UnknownRequiredScript {
                script_type_id: REQUIRED_SCRIPT_TYPE_ID,
                required_type_id: 0xdead_beef_dead_beef,
            })
        ));
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
    }

    #[test]
    fn shared_network_reference_identity_survives_cross_script_updates_without_churn() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let local_a = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
        let local_b = fixture.local_rid(entity, REFERENCE_SCRIPT_B);
        assert_eq!(local_a, local_b);
        assert_eq!(
            fixture.client.reference_mappings[&fixture.peer][&fixture.network_id]
                .resolve(NetworkReferenceId::new(700).unwrap()),
            Some(local_a)
        );
        assert_eq!(
            fixture
                .world
                .get_component::<ScriptReferenceTable>(entity)
                .unwrap()
                .len(),
            1
        );

        fixture
            .source
            .replace_fixed(fixture.source_id, 99_i32.to_le_bytes().to_vec())
            .unwrap();
        let update = fixture.batch(2, &[REFERENCE_SCRIPT_A], false);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
            .unwrap();
        assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_a);
        assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_B), local_a);
        let table = fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap();
        assert_eq!(table.get(local_a).unwrap().fixed(), 99_i32.to_le_bytes());
        let revision = table.revision();
        let graph_revision = table.graph_revision();

        let identical = fixture.batch(3, &[REFERENCE_SCRIPT_A], false);
        fixture
            .client
            .apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &identical,
            )
            .unwrap();
        let table = fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap();
        assert_eq!(table.len(), 1);
        assert_eq!(table.revision(), revision);
        assert_eq!(table.graph_revision(), graph_revision);
        assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_B), local_a);
    }

    #[test]
    fn clear_peer_removes_network_reference_identity_but_preserves_local_reference_graph() {
        let mut fixture = ReferenceFixture::new();
        let (entity, local_id) = fixture.install_local_reference_entity();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_B], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_id);
        assert!(fixture
            .client
            .reference_mappings
            .get(&fixture.peer)
            .and_then(|entities| entities.get(&fixture.network_id))
            .is_some());

        fixture
            .client
            .clear_peer(&mut fixture.world, fixture.peer)
            .unwrap();
        assert!(fixture.world.is_alive(entity));
        assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_id);
        assert!(!has_managed_script(
            &fixture.world,
            entity,
            REFERENCE_SCRIPT_B
        ));
        assert!(fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .get(local_id)
            .is_some());
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert!(fixture.client.reference_mappings.is_empty());
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
        assert_eq!(
            fixture.world.get_component::<ComponentDomainMarker>(entity),
            Some(&ComponentDomainMarker(73))
        );
    }

    #[test]
    fn reserved_spawn_with_references_binds_and_hydrates_the_reserved_entity() {
        let mut fixture = ReferenceFixture::new();
        let reserved = fixture.world.spawn();
        fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(
                fixture.peer,
                fixture.network_id,
                reserved,
                InboundEntityDomain::EcsIr,
            )
            .unwrap();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .resolve(fixture.peer, fixture.network_id),
            Some(reserved)
        );
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
            Ok(Some(InboundEntityLeaseState::Active))
        );
        assert_eq!(
            fixture
                .world
                .get_component::<ScriptReferenceTable>(reserved)
                .unwrap()
                .entity(),
            Some(reserved)
        );
        assert_eq!(fixture.client.reference_mapping_count, 1);
    }

    #[test]
    fn commit_preflight_rejects_reference_graph_change_without_losing_handle() {
        fn install_handle_before_commit(
            world: &mut World,
            callback: &mut dyn FnMut(&mut World),
        ) -> bool {
            let entity = PREFLIGHT_REFERENCE_ENTITY.with(Cell::get).unwrap();
            let reference_id = PREFLIGHT_REFERENCE_ID.with(Cell::get).unwrap();
            world
                .get_component_mut::<ScriptReferenceTable>(entity)
                .unwrap()
                .try_install_gc_handle(reference_id, GCHandle(0xfeed))
                .unwrap();
            callback(world);
            true
        }

        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let reference_id = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
        PREFLIGHT_REFERENCE_ENTITY.with(|slot| slot.set(Some(entity)));
        PREFLIGHT_REFERENCE_ID.with(|slot| slot.set(Some(reference_id)));
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(install_handle_before_commit));
        let update = fixture.batch(2, &[REFERENCE_SCRIPT_A], false);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &update,
            ),
            Err(EcsIrClientApplyError::CommitInvariant(
                "reference table changed after preparation"
            ))
        ));
        assert_eq!(
            fixture
                .world
                .get_component::<ScriptReferenceTable>(entity)
                .unwrap()
                .get(reference_id)
                .unwrap()
                .gc_handle(),
            GCHandle(0xfeed)
        );
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            NonZeroU64::new(1)
        );
        PREFLIGHT_REFERENCE_ENTITY.with(|slot| slot.set(None));
        PREFLIGHT_REFERENCE_ID.with(|slot| slot.set(None));
    }

    #[test]
    fn batch_despawn_without_teardown_observer_fires_lifecycle_once() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        assert_eq!(fixture.client.reference_mapping_count, 1);
        let entity = fixture.install_managed_lifecycle();
        let despawn = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Vec::new(),
            vec![fixture.network_id],
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &despawn)
            .unwrap();
        assert!(!fixture.world.is_alive(entity));
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert!(fixture.client.reference_mappings.is_empty());
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
        ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
    }

    #[test]
    fn clear_peer_without_teardown_observer_retires_handles_and_releases_budget() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture.install_managed_lifecycle();
        assert_eq!(fixture.client.reference_mapping_count, 1);
        assert_eq!(
            fixture
                .client
                .clear_peer(&mut fixture.world, fixture.peer)
                .unwrap(),
            1
        );
        assert!(!fixture.world.is_alive(entity));
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert!(fixture.client.reference_mappings.is_empty());
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
        ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
        let first_epoch = TEARDOWN_FIRST_STORAGE_EPOCH.with(Cell::get).unwrap();
        let last_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
        assert!(last_epoch >= first_epoch);
        assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > last_epoch);
        let reused = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &reused)
            .unwrap();
        assert_eq!(fixture.client.reference_mapping_count, 1);
    }

    #[test]
    fn clear_peer_missing_retirement_dispatcher_is_explicit_and_atomic() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        let local_id = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
        fixture
            .world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .unwrap()
            .try_install_gc_handle(local_id, GCHandle(0xbeef))
            .unwrap();
        assert!(matches!(
            fixture.client.clear_peer(&mut fixture.world, fixture.peer),
            Err(EcsIrClientApplyError::MissingRetirementDispatcher)
        ));
        assert!(fixture.world.is_alive(entity));
        assert_eq!(fixture.client.reference_mapping_count, 1);
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some());
    }

    #[test]
    fn clear_peer_rejects_reference_count_divergence_before_world_mutation() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture.client.reference_mapping_count = 0;
        assert!(matches!(
            fixture.client.clear_peer(&mut fixture.world, fixture.peer),
            Err(EcsIrClientApplyError::CommitInvariant(
                "client reference mapping count diverged"
            ))
        ));
        assert!(fixture.world.is_alive(entity));
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            NonZeroU64::new(1)
        );
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .resolve(fixture.peer, fixture.network_id),
            Some(entity)
        );
    }

    #[test]
    fn clear_peer_rejects_owned_script_count_divergence_before_world_mutation() {
        let mut fixture = Fixture::new();
        let initial = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture.client.owned_script_count = 0;
        assert!(matches!(
            fixture.client.clear_peer(&mut fixture.world, fixture.peer),
            Err(EcsIrClientApplyError::CommitInvariant(
                "client script ownership count diverged"
            ))
        ));
        assert!(fixture.world.is_alive(entity));
        assert!(has_managed_script(&fixture.world, entity, SCRIPT_TYPE_ID));
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .resolve(fixture.peer, fixture.network_id),
            Some(entity)
        );
    }

    #[test]
    fn reset_despawns_reserved_entity_before_first_snapshot() {
        let mut fixture = Fixture::new();
        let entity = fixture.world.spawn();
        fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(
                fixture.peer,
                fixture.network_id,
                entity,
                InboundEntityDomain::EcsIr,
            )
            .unwrap();
        assert_eq!(fixture.client.last_applied(fixture.peer), None);
        assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
        assert!(!fixture.world.is_alive(entity));
        assert!(fixture.world.resource::<NetworkEntityMappings>().is_empty());
    }

    #[test]
    fn reset_joins_despawns_then_publishes_a_postcommit_epoch() {
        #[derive(Default)]
        struct ObservedStorageEpochs(Vec<u64>);

        impl Resource for ObservedStorageEpochs {}

        fn observe_entity_removal(world: &mut World, _: Entity) {
            let revision = acacia_scripting_core::script_mutation::
                advance_or_join_script_storage_mutation_publication(world)
                .unwrap();
            world
                .resource_mut::<ObservedStorageEpochs>()
                .0
                .push(revision.get());
        }

        let mut fixture = Fixture::new();
        let second_network_id = NetworkEntityId::new(fixture.network_id.get() + 1).unwrap();
        let first = fixture.world.spawn();
        let second = fixture.world.spawn();
        fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(
                fixture.peer,
                fixture.network_id,
                first,
                InboundEntityDomain::EcsIr,
            )
            .unwrap();
        fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(
                fixture.peer,
                second_network_id,
                second,
                InboundEntityDomain::EcsIr,
            )
            .unwrap();
        fixture
            .world
            .insert_resource(ObservedStorageEpochs::default());
        fixture
            .world
            .register_despawn_observer(observe_entity_removal);
        fixture
            .world
            .insert_resource(ScriptTeardownObserverInstalled);

        assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 2);
        assert!(!fixture.world.is_alive(first));
        assert!(!fixture.world.is_alive(second));
        let observed = &fixture.world.resource::<ObservedStorageEpochs>().0;
        assert_eq!(observed.len(), 2);
        assert_eq!(observed[0], observed[1]);
        assert!(observed[0] < fixture.world.resource::<ScriptStorageEpoch>().get());
    }

    #[test]
    fn reset_uses_installed_observer_without_double_firing_and_reaches_zero_budget() {
        let mut fixture = ReferenceFixture::new();
        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture.install_managed_lifecycle();
        fixture.world.register_despawn_observer(|world, entity| {
            fire_entity_script_teardown(world, entity);
            world
                .resource_mut::<ManagedScriptStore>()
                .remove_entity(entity);
            fire_entity_reference_teardown(world, entity).unwrap();
        });
        fixture
            .world
            .insert_resource(ScriptTeardownObserverInstalled);
        assert_eq!(fixture.client.reference_mapping_count, 1);
        assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
        assert!(!fixture.world.is_alive(entity));
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert!(fixture.client.reference_mappings.is_empty());
        TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
    }

    #[test]
    fn ecs_ir_spawn_reuses_component_entity_and_clear_preserves_component_domain() {
        let mut fixture = ReferenceFixture::new();
        let entity = fixture.world.spawn();
        fixture
            .world
            .add_component(entity, ComponentDomainMarker(41));
        fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .insert(
                fixture.peer,
                fixture.network_id,
                entity,
                InboundEntityDomain::Components,
            )
            .unwrap();

        let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .resolve_inbound(fixture.peer, fixture.network_id),
            Ok(Some(entity))
        );
        assert_eq!(fixture.world.resource::<NetworkEntityMappings>().len(), 1);
        assert!(has_managed_script(
            &fixture.world,
            entity,
            REFERENCE_SCRIPT_A
        ));
        assert_eq!(
            fixture
                .world
                .get_component::<ScriptReferenceTable>(entity)
                .map(ScriptReferenceTable::len),
            Some(1)
        );

        assert_eq!(
            fixture
                .client
                .clear_peer(&mut fixture.world, fixture.peer)
                .unwrap(),
            1
        );
        assert!(fixture.world.is_alive(entity));
        assert_eq!(
            fixture.world.get_component::<ComponentDomainMarker>(entity),
            Some(&ComponentDomainMarker(41))
        );
        assert!(!has_managed_script(
            &fixture.world,
            entity,
            REFERENCE_SCRIPT_A
        ));
        assert!(fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .is_none());
        assert!(fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .is_none());
        assert!(fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .is_none());
        let mappings = fixture.world.resource::<NetworkEntityMappings>();
        assert_eq!(
            mappings.inbound_state(
                fixture.peer,
                fixture.network_id,
                InboundEntityDomain::Components,
            ),
            Ok(Some(InboundEntityLeaseState::Active))
        );
        assert_eq!(
            mappings.inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
            Ok(None)
        );
        let release = fixture
            .world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(
                fixture.peer,
                fixture.network_id,
                InboundEntityDomain::Components,
            )
            .unwrap();
        assert!(release.physical_removed);
        assert!(fixture.world.despawn(entity));
        assert!(!fixture.world.is_alive(entity));
    }

    #[test]
    fn dispatch_scope_brackets_the_entire_world_commit() {
        thread_local! {
            static SCOPE_ENTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        fn scope(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
            let peer = ConnectionId(7);
            let network_id = NetworkEntityId::new(9).unwrap();
            assert!(world
                .resource::<NetworkEntityMappings>()
                .resolve(peer, network_id)
                .is_none());
            SCOPE_ENTERED.with(|entered| {
                assert!(!entered.replace(true));
            });
            callback(world);
            let entity = world
                .resource::<NetworkEntityMappings>()
                .resolve(peer, network_id)
                .expect("commit must finish inside the dispatch scope");
            assert!(world.get_component::<PendingScriptFields>(entity).is_some());
            SCOPE_ENTERED.with(|entered| assert!(entered.replace(false)));
            true
        }

        let mut fixture = Fixture::new();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(scope));
        let batch = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
        SCOPE_ENTERED.with(|entered| assert!(!entered.get()));
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }

    #[test]
    fn client_state_is_published_before_dispatch_scope_flushes() {
        fn panic_after_commit(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
            callback(world);
            panic!("scope flush failed after commit");
        }

        let mut fixture = Fixture::new();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(panic_after_commit));
        let batch = fixture.snapshot_batch(1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            )
        }));

        assert!(result.is_err());
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
        assert!(fixture.client.schema.is_some());
        assert!(fixture.client.known_peers.contains(&fixture.peer));
        assert_eq!(fixture.client.owned_script_count, 1);
        assert_eq!(fixture.client.script_ownership[&fixture.peer].len(), 1);
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some());
    }

    #[test]
    fn dispatch_scope_cannot_downgrade_a_transaction_panic_to_recoverable_error() {
        fn swallow_transaction_panic(
            world: &mut World,
            callback: &mut dyn FnMut(&mut World),
        ) -> bool {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(world)));
            false
        }

        let mut fixture = Fixture::new();
        fixture.world.on_add(
            ComponentTypeId::of::<PendingScriptFields>(),
            ComponentHook {
                label: "panic_after_ecs_ir_commit",
                callback: Arc::new(|_, _| panic!("component hook failed after commit")),
            },
        );
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(swallow_transaction_panic));
        let batch = fixture.snapshot_batch(1);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            )
        }));

        assert!(result.is_err());
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some());
    }

    #[test]
    fn active_managed_dispatch_rejects_client_mutations_before_state_changes() {
        let mut fixture = Fixture::new();
        let serial = 47;
        fixture.world.insert_resource(
            ActiveManagedDispatchSerial::new(serial).expect("test serial is nonzero"),
        );
        let batch = fixture.snapshot_batch(1);

        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
        ));
        assert!(fixture.client.schema.is_none());
        assert!(fixture.client.last_applied.is_empty());
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());

        fixture
            .world
            .remove_resource::<ActiveManagedDispatchSerial>();
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture.world.insert_resource(
            ActiveManagedDispatchSerial::new(serial).expect("test serial is nonzero"),
        );

        assert!(matches!(
            fixture.client.clear_peer(&mut fixture.world, fixture.peer),
            Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
        ));
        assert!(matches!(
            fixture.client.reset(&mut fixture.world),
            Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
        ));
        assert!(fixture.world.is_alive(entity));
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
        assert!(fixture.client.known_peers.contains(&fixture.peer));
        assert_eq!(fixture.client.owned_script_count, 1);
    }

    #[test]
    fn dispatch_scope_double_invoke_panics_after_one_commit() {
        fn double_invoke(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
            callback(world);
            callback(world);
            true
        }

        let mut fixture = Fixture::new();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(double_invoke));
        let batch = fixture.snapshot_batch(1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            )
        }));
        assert!(result.is_err());
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .peer_len(fixture.peer),
            1
        );
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }

    #[test]
    fn dispatch_scope_invoke_then_reject_panics_after_one_commit() {
        fn invoke_then_reject(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
            callback(world);
            false
        }

        let mut fixture = Fixture::new();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(invoke_then_reject));
        let batch = fixture.snapshot_batch(1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            )
        }));

        assert!(result.is_err());
        assert_eq!(
            fixture
                .world
                .resource::<NetworkEntityMappings>()
                .peer_len(fixture.peer),
            1
        );
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
    }

    #[test]
    fn managed_dispatch_without_scope_rejects_before_state_changes() {
        let mut fixture = Fixture::new();
        fixture.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(teardown_dispatch),
        });
        let batch = fixture.snapshot_batch(1);

        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::MissingDispatchScope)
        ));
        assert!(fixture.client.schema.is_none());
        assert!(fixture.client.last_applied.is_empty());
        assert!(fixture.client.known_peers.is_empty());
        assert_eq!(fixture.client.reference_mapping_count, 0);
        assert!(fixture.client.reference_mappings.is_empty());
        assert_eq!(fixture.client.owned_script_count, 0);
        assert!(fixture.client.script_ownership.is_empty());
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
    }

    #[test]
    fn callback_free_dispatcher_without_scope_keeps_headless_apply_enabled() {
        let mut fixture = Fixture::new();
        fixture.world.insert_resource(ScriptDispatcher::new());
        let batch = fixture.snapshot_batch(1);

        let ack = fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
            .unwrap();

        assert_eq!(ack.sequence(), NonZeroU64::MIN);
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            Some(NonZeroU64::MIN)
        );
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some());
    }

    #[test]
    fn commit_preflight_rejects_scope_mutation_before_applying_entity_state() {
        fn change_mapping_during_scope(
            world: &mut World,
            callback: &mut dyn FnMut(&mut World),
        ) -> bool {
            let peer = ConnectionId(7);
            let network_id = NetworkEntityId::new(9).unwrap();
            let release = world
                .resource_mut::<NetworkEntityMappings>()
                .release_inbound(peer, network_id, InboundEntityDomain::EcsIr)
                .unwrap();
            callback(world);
            world
                .resource_mut::<NetworkEntityMappings>()
                .insert(peer, network_id, release.entity, InboundEntityDomain::EcsIr)
                .unwrap();
            true
        }

        let mut fixture = Fixture::new();
        let initial = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(change_mapping_during_scope));
        let update = fixture.snapshot_batch_with_health(2, 35, false);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &update,
            ),
            Err(EcsIrClientApplyError::CommitInvariant(
                "entity plan target changed after preparation"
            ))
        ));
        let fixed = managed_fixed_fields(&fixture.world, entity, SCRIPT_TYPE_ID);
        assert_eq!(i32::from_le_bytes(fixed.try_into().unwrap()), 120);
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            NonZeroU64::new(1)
        );
    }

    #[test]
    fn storage_publication_rejects_attachment_adoption_inside_dispatch_scope() {
        fn adopt_attachment_during_scope(
            world: &mut World,
            callback: &mut dyn FnMut(&mut World),
        ) -> bool {
            let peer = ConnectionId(7);
            let network_id = NetworkEntityId::new(9).unwrap();
            let entity = world
                .resource::<NetworkEntityMappings>()
                .resolve(peer, network_id)
                .unwrap();
            let slot = ScriptSlot::new(
                GCHandle(0xface),
                super::entity_bits(entity),
                CallbackMask::NONE,
            );
            world
                .resource_mut::<ManagedScriptStore>()
                .adopt_neutralized(entity, ScriptTypeId(SCRIPT_TYPE_ID), slot, 4)
                .unwrap();
            callback(world);
            true
        }

        let mut fixture = Fixture::new();
        let initial = fixture.snapshot_batch(1);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
            .unwrap();
        let entity = fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .unwrap();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(adopt_attachment_during_scope));

        let update = fixture.snapshot_batch_with_health(2, 35, false);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &update,
            ),
            Err(EcsIrClientApplyError::CommitInvariant(
                "managed script topology changed after preparation"
            ))
        ));
        let entry = fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
            .unwrap();
        assert_eq!(entry.slot().gc_handle, 0xface);
        assert_eq!(entry.fixed_fields(), 120_i32.to_le_bytes());
        assert_eq!(
            fixture.client.last_applied(fixture.peer),
            NonZeroU64::new(1)
        );
    }

    #[test]
    fn rejected_dispatch_scope_leaves_world_and_client_state_unchanged() {
        fn reject(_: &mut World, _: &mut dyn FnMut(&mut World)) -> bool {
            false
        }

        let mut fixture = Fixture::new();
        fixture
            .world
            .insert_resource(ScriptDispatchScope::new(reject));
        let batch = fixture.snapshot_batch(1);
        assert!(matches!(
            fixture.client.apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &batch,
            ),
            Err(EcsIrClientApplyError::DispatchScopeRejected)
        ));
        assert!(fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none());
        assert_eq!(fixture.client.last_applied(fixture.peer), None);
        assert!(fixture.client.reference_mappings.is_empty());
        assert!(fixture.client.schema.is_none());
    }
}
