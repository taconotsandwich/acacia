use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{ComponentTypeId, Entity};
use acacia_script_fields::{DynamicScriptFields, PendingScriptFields, ScriptReferenceTable};
#[cfg(feature = "native-script-replication")]
use acacia_script_host::field_access::PreparedScriptFields;
use acacia_scripting_core::script_packet::RetirementIdentity;

use super::super::entity::{InboundEntityLeaseState, NetworkEntityId};
use super::super::schema::MAX_SCRIPT_SCHEMA_ROWS;
use super::super::script::PreparedScriptApply;
use super::super::script_reference::NetworkReferenceMap;
use super::super::wire::NetworkScriptKey;
use super::ClientApplyError;

pub(super) struct PreparedIncoming {
    pub(super) key: NetworkScriptKey,
    pub(super) apply: PreparedScriptApply,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct ScriptOwnership {
    pub(super) direct: BTreeSet<u64>,
    pub(super) automatic: BTreeSet<u64>,
}

impl ScriptOwnership {
    pub(super) fn len(&self) -> usize {
        self.direct.len() + self.automatic.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.direct.is_empty() && self.automatic.is_empty()
    }

    pub(super) fn contains(&self, script_type_id: u64) -> bool {
        self.direct.contains(&script_type_id) || self.automatic.contains(&script_type_id)
    }

    pub(super) fn all(&self) -> impl Iterator<Item = u64> + '_ {
        self.direct.iter().chain(&self.automatic).copied()
    }

    pub(super) fn validate(&self, entity: NetworkEntityId) -> Result<(), ClientApplyError> {
        if self
            .direct
            .iter()
            .any(|script_type_id| self.automatic.contains(script_type_id))
        {
            return Err(ClientApplyError::CommitInvariant(
                "direct and automatic script ownership overlap",
            ));
        }
        let actual = self.len();
        if actual > MAX_SCRIPT_SCHEMA_ROWS {
            return Err(ClientApplyError::EntityOwnedScriptLimit {
                entity,
                limit: MAX_SCRIPT_SCHEMA_ROWS,
                actual,
            });
        }
        Ok(())
    }
}

pub(super) struct BatchPlan {
    pub(super) spawns: Vec<SpawnPlan>,
    pub(super) despawns: Vec<DespawnPlan>,
    pub(super) entities: Vec<EntityPlan>,
    pub(super) owners: Vec<super::owner::OwnerPlan>,
    pub(super) has_retirements: bool,
    pub(super) reference_mapping_updates: Vec<ReferenceMappingUpdate>,
    pub(super) reference_mapping_count: usize,
    pub(super) ownership_updates: Vec<OwnershipUpdate>,
    pub(super) owned_script_count: usize,
}

impl BatchPlan {
    pub(super) fn take_client_commit(&mut self) -> ClientCommit {
        ClientCommit {
            reference_mapping_updates: std::mem::take(&mut self.reference_mapping_updates),
            reference_mapping_count: self.reference_mapping_count,
            ownership_updates: std::mem::take(&mut self.ownership_updates),
            owned_script_count: self.owned_script_count,
        }
    }
}

pub(super) type ReferenceMappingUpdate = (NetworkEntityId, Option<NetworkReferenceMap>);
pub(super) type OwnershipUpdate = (NetworkEntityId, Option<ScriptOwnership>);

pub(super) struct ClientCommit {
    pub(super) reference_mapping_updates: Vec<ReferenceMappingUpdate>,
    pub(super) reference_mapping_count: usize,
    pub(super) ownership_updates: Vec<OwnershipUpdate>,
    pub(super) owned_script_count: usize,
}

pub(super) struct ClientReferenceMappingState<'a> {
    pub(super) peer: Option<&'a BTreeMap<NetworkEntityId, NetworkReferenceMap>>,
    pub(super) total: usize,
}

pub(super) struct ClientOwnershipState<'a> {
    pub(super) peer: Option<&'a BTreeMap<NetworkEntityId, ScriptOwnership>>,
    pub(super) total: usize,
}

pub(super) struct ClientReplicationState<'a> {
    pub(super) references: ClientReferenceMappingState<'a>,
    pub(super) ownership: ClientOwnershipState<'a>,
    /// The entities already built from the assets that the batch spawns.
    pub(super) hydrated: &'a BTreeMap<NetworkEntityId, Entity>,
}

pub(super) struct SpawnPlan {
    pub(super) network_id: NetworkEntityId,
    pub(super) lease: SpawnLeasePlan,
    pub(super) node: Option<super::super::wire::ReplicatedNode>,
}

pub(super) struct DespawnPlan {
    pub(super) network_id: NetworkEntityId,
    pub(super) entity: Entity,
    pub(super) lease_state: InboundEntityLeaseState,
    /// The release of the peer's scripts, checked but never applied: they go
    /// with the entity. A reserved entity has none.
    pub(super) cleanup: Option<EntityPlan>,
    /// The nodes that only this client has and that go with the entity, each
    /// after the ones below it.
    pub(super) local_nodes: Vec<Entity>,
}

impl DespawnPlan {
    /// Every entity that goes, in order.
    pub(super) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.local_nodes.iter().copied().chain([self.entity])
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpawnLeasePlan {
    Asset(Entity),
    Reserved(Entity),
    New,
}

impl SpawnLeasePlan {
    /// The entity the spawn takes over, or `None` when the commit creates it.
    pub(super) fn entity(self) -> Option<Entity> {
        match self {
            Self::Asset(entity) | Self::Reserved(entity) => Some(entity),
            Self::New => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum EntityTarget {
    Existing(Entity),
    Spawn {
        network_id: NetworkEntityId,
        existing: Option<Entity>,
        authored: bool,
    },
}

pub(super) struct EntityPlan {
    pub(super) network_id: NetworkEntityId,
    pub(super) target: EntityTarget,
    pub(super) storage_writes: Vec<ScriptStorageWrite>,
    pub(super) dynamic: DynamicScriptFields,
    pub(super) dynamic_changed: bool,
    pub(super) pending: PendingScriptFields,
    pub(super) pending_changed: bool,
    pub(super) removals: Vec<RemovalPlan>,
    pub(super) references: Option<ReferencePlan>,
    pub(super) touched_scripts: Vec<TouchedScript>,
}

pub(super) struct EntityMutationInput {
    pub(super) incoming: Vec<PreparedIncoming>,
    pub(super) removals: Vec<NetworkScriptKey>,
    pub(super) current_network_references: NetworkReferenceMap,
    pub(super) current_ownership: ScriptOwnership,
    pub(super) release_all: bool,
}

#[derive(Clone, Copy)]
pub(super) struct TouchedScript {
    pub(super) script_type_id: u64,
    pub(super) packet_layout_id: u64,
    pub(super) attachment_identity: Option<u64>,
    pub(super) removed: bool,
}

pub(super) struct ScriptStorageWrite {
    pub(super) enabled: bool,
    pub(super) script_type_id: u64,
    pub(super) insert: bool,
    pub(super) value: ScriptStorageValue,
}

pub(super) enum ScriptStorageValue {
    Managed {
        fixed_fields: Vec<u8>,
        callback_mask: acacia_scripting_core::CallbackMask,
    },
    #[cfg(feature = "native-script-replication")]
    Native {
        component: ComponentTypeId,
        instance: PreparedScriptFields,
    },
}

pub(super) struct RemovalPlan {
    pub(super) script_type_id: u64,
    pub(super) native_component: Option<ComponentTypeId>,
}

pub(super) struct ReferencePlan {
    pub(super) base: Option<(acacia_script_fields::ReferenceOwnerId, u64, u64)>,
    pub(super) staged: ScriptReferenceTable,
    pub(super) remove_component: bool,
    pub(super) retirements: Vec<RetirementIdentity>,
}
