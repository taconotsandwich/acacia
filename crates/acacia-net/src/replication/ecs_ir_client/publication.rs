use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::{ChangeCursor, World};
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::script_packet::OwnerKey;
use acacia_scripting_core::script_teardown::ScriptTeardownObserverInstalled;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::{
        ManagedScriptStore, ScriptStorageMutation, ScriptStorageMutationPublication,
        advance_script_storage_mutation_publication, begin_script_storage_mutation_publication,
    },
};

use crate::core::net::ConnectionId;

use super::super::entity::{NetworkEntityId, NetworkEntityMappings};
#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::plan::{BatchPlan, EntityPlan, EntityTarget, TouchedScript};
use super::{EcsIrClientApplyError, entity_bits};

struct ScriptOwnerResyncPlan {
    peer: ConnectionId,
    network_id: NetworkEntityId,
    entity: Option<Entity>,
    script: TouchedScript,
}

pub(super) struct StoragePublicationPlan {
    changed: bool,
    store_topology_revision: u64,
    native_change_cursor: Option<ChangeCursor>,
    owner_resyncs: Vec<ScriptOwnerResyncPlan>,
}

impl StoragePublicationPlan {
    pub(super) fn begin(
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
        if self
            .native_change_cursor
            .is_some_and(|cursor| cursor != world.change_cursor())
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "native script state changed after preparation",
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

    pub(super) fn finish(
        self,
        world: &mut World,
        publication: Option<ScriptStorageMutationPublication>,
    ) {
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

pub(super) fn prepare_storage_publication<'a>(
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
        #[cfg(feature = "native-script-replication")]
        native_change_cursor: world
            .get_resource::<NativeScriptReplication>()
            .map(|_| world.change_cursor()),
        #[cfg(not(feature = "native-script-replication"))]
        native_change_cursor: None,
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
    let field_map = world.get_resource::<FieldMapResource>();
    let mut active = Vec::new();
    for (script_type_id, entry) in store.scripts_for_entity(entity) {
        let attachment_identity = entry.attachment_identity();
        if attachment_identity == 0 {
            continue;
        }
        let packet_layout_id = field_map
            .as_ref()
            .ok_or(EcsIrClientApplyError::MissingFieldMap)?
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
    #[cfg(feature = "native-script-replication")]
    if let Some(native) = world.get_resource::<NativeScriptReplication>() {
        for entry in native.registry.iter() {
            let component = entry.component_type_id().expect("registered native column");
            let Some(attachment) = world.component_added_at(entity, component) else {
                continue;
            };
            let script_type_id = entry.type_id().0;
            let packet_layout_id = native
                .field_map
                .script_packet_layout_id(script_type_id)
                .map_err(|_| EcsIrClientApplyError::MissingScriptPacketLayout { script_type_id })?;
            active.push(TouchedScript {
                script_type_id,
                packet_layout_id,
                attachment_identity: Some(attachment.get()),
                removed: true,
            });
        }
    }
    Ok(active)
}
