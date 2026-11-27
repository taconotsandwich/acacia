mod assets;
mod authored;
mod commit;
mod entity;
mod error;
mod native;
mod nodes;
mod owner;
mod plan;
mod prepare;
mod publication;
mod schema;

use commit::{commit_batch, preflight_commit_batch};
pub use error::EcsIrClientApplyError;
use plan::{
    ClientCommit, ClientOwnershipState, ClientReferenceMappingState, ClientReplicationState,
    ScriptOwnership,
};
use prepare::{prepare_batch, prepare_peer_cleanup};
#[cfg(test)]
use prepare::{project_owned_script_count, project_reference_mapping_count};
use publication::prepare_storage_publication;
use schema::{CompiledClientSchema, CompiledRequirementPlan, client_schema_key, snapshot_metadata};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_scripting_core::ScriptDispatchScope;
use acacia_scripting_core::managed_dispatch::{
    ActiveManagedDispatchSerial, has_managed_dispatch_callback,
};

#[cfg(test)]
use acacia_core::ComponentTypeId;
#[cfg(test)]
use acacia_script_fields::field_map::{DynamicFieldDefault, FieldBlobEntry, FieldMapResource};
#[cfg(test)]
use acacia_script_fields::reference_table::ScriptReferenceTable;
#[cfg(test)]
use acacia_scripting_core::script_packet::OwnerKey;
#[cfg(test)]
use acacia_scripting_core::script_teardown::{
    fire_entity_reference_teardown, fire_entity_script_teardown,
};
#[cfg(test)]
use std::collections::BTreeSet;
#[cfg(test)]
use {
    acacia_script_fields::{
        DynamicFieldValue, DynamicScriptFields, PendingScriptFieldOrigin, PendingScriptFields,
    },
    acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptTypeId, ScriptTypeMap},
};

use crate::core::net::ConnectionId;

use super::ecs_ir_wire::{EcsIrAck, EcsIrSnapshotBatch, EcsIrSnapshotTime};
use super::entity::{
    InboundEntityDomain, MAX_NETWORK_ENTITY_PEERS, NetworkEntityId, NetworkEntityMappings,
};
use super::script::ScriptReplicationCatalog;
use super::script_reference::{MAX_NETWORK_REFERENCES_PER_ENTITY, NetworkReferenceMap};

#[cfg(test)]
use super::ecs_ir_wire::EcsIrScriptKey;
#[cfg(test)]
use super::entity::InboundEntityLeaseState;

pub const MAX_ECS_IR_CLIENT_NETWORK_REFERENCES: usize = MAX_NETWORK_REFERENCES_PER_ENTITY * 16;
pub const MAX_ECS_IR_CLIENT_OWNED_SCRIPTS: usize = 262_144;

#[derive(Default)]
pub struct EcsIrClientReplication {
    assets: assets::AssetLoads,
    last_applied: HashMap<ConnectionId, NonZeroU64>,
    last_time: HashMap<ConnectionId, EcsIrSnapshotTime>,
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
        if self.last_time.get(&peer).is_some_and(|previous| {
            batch.time().tick < previous.tick || batch.time().elapsed_nanos < previous.elapsed_nanos
        }) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "authority snapshot time moved backwards",
            ));
        }
        let local_batch = catalog
            .decode_network_batch(batch)
            .map_err(|error| match error {
                super::script::ScriptReplicationError::NonCanonicalSnapshotOrder { index } => {
                    EcsIrClientApplyError::NonCanonicalScriptOrder { index }
                }
                error => error.into(),
            })?;
        let batch = &local_batch;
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
        let instances = self.assets.prepare(world, peer, batch)?;
        let sequence = batch.sequence();
        world.try_defer_component_hooks(move |world| {
            let mut staged = assets::StagedNodes::new(world, peer, instances)?;
            let world = &mut *staged.world;
            let schema = schema_candidate
                .as_ref()
                .or(self.schema.as_ref())
                .expect("compiled client schema was installed");
            let mut plan = prepare_batch(
                world,
                peer,
                catalog,
                schema,
                batch,
                &staged.entities,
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
            super::input_progress::validate_client(world, peer, catalog, batch)?;
            let storage_publication = prepare_storage_publication(world, [(peer, &plan)])?;
            let ack = run_once_in_dispatch_scope(world, move |world| {
                preflight_commit_batch(world, peer, &plan)?;
                super::input_progress::validate_client(world, peer, catalog, batch)?;
                let storage_token = storage_publication.begin(world)?;
                let committed = plan.take_client_commit();
                self.publish_commit(peer, committed);
                if let Some(schema) = schema_candidate {
                    self.schema = Some(schema);
                }
                self.known_peers.insert(peer);
                self.last_applied.insert(peer, sequence);
                self.last_time.insert(peer, batch.time());
                commit_batch(world, peer, plan);
                storage_publication.finish(world, storage_token);
                let generation = world
                    .get_resource::<super::ReplicationBridgeSession>()
                    .map_or(0, |bridge| bridge.status().generation);
                if let Some(mut progress) = world.remove_resource::<super::ScriptInputProgress>() {
                    progress.publish(world, generation, peer, batch);
                    world.insert_resource(progress);
                }
                crate::rpc::prediction::applied_snapshot(world, peer, batch);
                super::script_interpolation::applied_snapshot(world, peer, batch);
                Ok(EcsIrAck::new(sequence))
            })?;
            staged.publish();
            Ok(ack)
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
        self.assets.clear_peer(peer);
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
                self.last_time.remove(&peer);
                if let Some(interpolation) =
                    world.get_resource_mut::<super::script_interpolation::ScriptInterpolation>()
                {
                    interpolation.clear_peer(peer);
                }
                if let Some(progress) = world.get_resource_mut::<super::ScriptInputProgress>() {
                    progress.clear_peer(peer);
                }
                self.known_peers.remove(&peer);
                commit_batch(world, peer, plan);
                storage_publication.finish(world, storage_token);
                Ok(count)
            })
        })
    }

    pub fn reset(&mut self, world: &mut World) -> Result<usize, EcsIrClientApplyError> {
        reject_managed_dispatch_reentry(world)?;
        self.assets.clear();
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
        drop(mappings);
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
                self.last_time.clear();
                if let Some(interpolation) =
                    world.get_resource_mut::<super::script_interpolation::ScriptInterpolation>()
                {
                    interpolation.clear();
                }
                if let Some(progress) = world.get_resource_mut::<super::ScriptInputProgress>() {
                    progress.clear();
                }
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
    let Some(scope) = world
        .get_resource::<ScriptDispatchScope>()
        .map(|scope| *scope)
    else {
        if has_managed_dispatch_callback(world) {
            return Err(EcsIrClientApplyError::MissingDispatchScope);
        }
        return operation(world);
    };
    let mut operation = Some(operation);
    let mut result = None;
    let mut invocations = 0usize;
    let accepted = {
        let mut callback = |world: &mut World| {
            invocations = invocations
                .checked_add(1)
                .expect("script dispatch scope invocation count overflow");
            let Some(operation) = operation.take() else {
                return;
            };
            result = Some(operation(world));
        };
        scope.run(world, &mut callback)
    };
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

fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | u64::from(entity.index())
}

#[cfg(test)]
#[path = "../../tests/replication/ecs_ir_client/mod.rs"]
mod tests;
