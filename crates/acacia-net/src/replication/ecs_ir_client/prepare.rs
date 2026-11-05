use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::World;
use acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback;

use crate::core::net::ConnectionId;

use super::super::ecs_ir_wire::{EcsIrScriptKey, EcsIrSnapshotBatch};
use super::super::entity::{
    InboundEntityDomain, InboundEntityLeaseState, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER,
    NetworkEntityId, NetworkEntityMappings,
};
use super::super::script::{
    ScriptReplicationCatalog, decode_script_snapshot, prepare_script_snapshot,
};
use super::super::script_reference::NetworkReferenceMap;
use super::entity::{ensure_alive, preflight_entity_teardown, prepare_entity};
use super::plan::{
    BatchPlan, ClientOwnershipState, ClientReferenceMappingState, ClientReplicationState,
    DespawnPlan, EntityMutationInput, EntityTarget, PreparedIncoming, ScriptOwnership,
    SpawnLeasePlan, SpawnPlan,
};
use super::schema::{CompiledClientSchema, validate_cleanup_schema};
use super::{
    EcsIrClientApplyError, MAX_ECS_IR_CLIENT_NETWORK_REFERENCES, MAX_ECS_IR_CLIENT_OWNED_SCRIPTS,
};

pub(super) fn project_reference_mapping_count(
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

pub(super) fn project_owned_script_count(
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

pub(super) fn prepare_peer_cleanup(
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
        owners: Vec::new(),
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

pub(super) fn prepare_batch(
    world: &World,
    peer: ConnectionId,
    catalog: &ScriptReplicationCatalog,
    schema: &CompiledClientSchema,
    batch: &EcsIrSnapshotBatch,
    hydrated: &BTreeMap<NetworkEntityId, acacia_core::Entity>,
    state: ClientReplicationState<'_>,
) -> Result<BatchPlan, EcsIrClientApplyError> {
    let metadata = &schema.metadata;
    let requirements = &schema.requirements;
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
                    hydrated
                        .get(network_id)
                        .copied()
                        .map_or(SpawnLeasePlan::NewPhysical, SpawnLeasePlan::Asset)
                }
            },
        };
        let node = batch
            .nodes()
            .binary_search_by_key(network_id, |node| node.entity)
            .ok()
            .map(|index| batch.nodes()[index]);
        if let Some(node) = node {
            acacia_node::validate_node_initialization(
                world,
                entity.or_else(|| hydrated.get(network_id).copied()),
                node.dimension,
            )?;
        }
        spawns.push(SpawnPlan {
            network_id: *network_id,
            lease,
            node,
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
    super::nodes::preflight(world, peer, &spawns)?;
    let owners = super::owner::prepare_owners(world, peer, batch.owners(), &spawn_leases)?;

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
                SpawnLeasePlan::Asset(entity)
                | SpawnLeasePlan::Reserved(entity)
                | SpawnLeasePlan::ExistingPhysical(entity) => Some(*entity),
                SpawnLeasePlan::NewPhysical => None,
            };
            (
                EntityTarget::Spawn {
                    network_id,
                    existing,
                    authored: matches!(lease, SpawnLeasePlan::Asset(_)),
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
        owners,
        has_retirements,
        reference_mapping_updates: reference_mapping_updates.into_iter().collect(),
        reference_mapping_count,
        ownership_updates: ownership_updates.into_iter().collect(),
        owned_script_count,
    })
}
