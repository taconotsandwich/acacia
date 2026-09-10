use std::collections::{BTreeMap, BTreeSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    DynamicFieldDefault, FieldBlobEntry, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback;
use acacia_scripting_core::reference_table::{
    CollectedReference, ReferencePayload, ScriptReferenceTable,
};
use acacia_scripting_core::script_packet::RetirementIdentity;
use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, ManagedScriptEntry, ManagedScriptStore,
    PendingScriptFieldOrigin, PendingScriptFields, ScriptTypeId,
};

use super::super::entity::NetworkEntityId;
use super::super::script::{PreparedScriptStorageApply, ScriptReplicationCatalog};
use super::super::script_reference::{
    resolve_script_reference_fields_in_transaction, NetworkReferenceApplyContext,
    NetworkReferenceMap,
};
use super::plan::{
    EntityMutationInput, EntityPlan, EntityTarget, ReferencePlan, RemovalPlan, ScriptOwnership,
    ScriptStorageWrite, TouchedScript,
};
use super::schema::{CompiledRequirementPlan, MetadataSnapshot, ScriptMetadata};
use super::EcsIrClientApplyError;

pub(super) fn ensure_alive(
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

pub(super) fn preflight_entity_teardown(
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

pub(super) fn prepare_entity(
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
    let authored_spawn = matches!(target, EntityTarget::Spawn { authored: true, .. });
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
        .and_then(|entity| {
            world
                .get_component::<PendingScriptFields>(entity)
                .map(|pending| pending.clone())
        })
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
        if pending_origin(&pending, &info.type_name).is_some_and(|origin| {
            !authored_spawn || origin != PendingScriptFieldOrigin::AuthoredFields
        }) {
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
        removal_plans.push(RemovalPlan {
            script_type_id,
            native_component: info.native_component,
        });
        dynamic.remove_script(script_type_id);
        remove_pending_script(&mut pending, &info.type_name);
    }

    requirements.validate_closure(&post_scripts)?;
    requirements.order_removals(&mut removal_plans);

    let mut fixed = BTreeMap::<u64, Vec<u8>>::new();
    for script_type_id in &new_scripts {
        let info = &metadata.scripts[script_type_id];
        let mut blob = info.field_map.default_blob.clone();
        if authored_spawn {
            super::authored::seed(
                &pending,
                &info.type_name,
                &info.field_map,
                &mut blob,
                &mut dynamic,
            )?;
        }
        let enabled = pending.is_enabled(&info.type_name).unwrap_or(true);
        pending.insert_existing_native(info.type_name.clone());
        pending.set_enabled(&info.type_name, enabled);
        fixed.insert(*script_type_id, blob);
    }
    for script in &incoming {
        let script_type_id = script.key.script_type_id();
        let info = &metadata.scripts[&script_type_id];
        if let std::collections::btree_map::Entry::Vacant(entry) = fixed.entry(script_type_id) {
            #[cfg(feature = "native-script-replication")]
            if info.native_component.is_some() {
                let entity = existing.ok_or(EcsIrClientApplyError::MissingFixedStorage {
                    entity: network_id,
                    script_type_id,
                })?;
                let snapshot = super::native::capture(world, entity, info)?;
                for (name, value) in snapshot.dynamic.iter_script(script_type_id) {
                    dynamic.set(script_type_id, name.to_owned(), value.clone());
                }
                entry.insert(snapshot.fixed);
                continue;
            }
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
    let mut reference_base = live_table
        .as_ref()
        .map(|table| (table.owner(), table.revision(), table.graph_revision()));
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
            let insert = new_scripts.contains(&script_type_id);
            let value = super::native::prepare(
                world,
                existing.filter(|_| !insert),
                script,
                fixed_fields,
                &dynamic,
            )?;
            Ok(ScriptStorageWrite {
                enabled: pending.is_enabled(&script.type_name).unwrap_or(true),
                script_type_id,
                insert,
                value,
            })
        })
        .collect::<Result<Vec<_>, EcsIrClientApplyError>>()?;
    for (script_type_id, script) in &metadata.scripts {
        if script.native_component.is_some() {
            dynamic.remove_script(*script_type_id);
        }
    }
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
                    if let Some(component) = metadata.scripts[&script_type_id].native_component {
                        return world
                            .component_added_at(entity, component)
                            .map(|cursor| cursor.get());
                    }
                    let store = world.resource::<ManagedScriptStore>();
                    store
                        .get(entity, ScriptTypeId(script_type_id))
                        .map(ManagedScriptEntry::attachment_identity)
                })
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
    if let Some(component) = script.native_component {
        return world.component_added_at(entity, component).is_some();
    }
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, ScriptTypeId(script.field_map.type_id)))
        || world
            .get_component::<PendingScriptFields>(entity)
            .and_then(|pending| pending_origin(&pending, &script.type_name))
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
    let bytes = {
        let store = world.get_resource::<ManagedScriptStore>().ok_or(
            EcsIrClientApplyError::MissingFixedStorage {
                entity: network_id,
                script_type_id,
            },
        )?;
        let entry = store.get(entity, ScriptTypeId(script_type_id)).ok_or(
            EcsIrClientApplyError::MissingFixedStorage {
                entity: network_id,
                script_type_id,
            },
        )?;
        entry.fixed_fields().to_vec()
    };
    if bytes.len() != info.blob_size {
        return Err(EcsIrClientApplyError::FixedStorageMetadata { script_type_id });
    }
    Ok(bytes)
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
