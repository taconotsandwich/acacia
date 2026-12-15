use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::managed_dispatch::{
    advance_reference_retirement_epoch, dispatch_reference_retirements, has_managed_dispatch_callback,
};
use acacia_scripting_core::script_packet::RetirementIdentity;
use {
    acacia_script_fields::{PendingScriptFields, ReferencePayload, ReferenceTableError, ScriptReferenceTable},
    acacia_scripting_core::ManagedScriptStore,
};

use super::ScriptPacketStorageError;

/// Failure returned by [`collect_deferred_script_references_from_world`].
#[derive(Debug)]
pub enum DeferredReferenceCollectionError {
    EntityNotAlive,
    MissingManagedScriptStore,
    MissingFieldMap,
    MissingScriptLayout { script_type_id: u64 },
    FixedFieldStorageSizeMismatch { script_type_id: u64 },
    MissingDynamicField { script_type_id: u64, field: String },
    ReferenceTable(ReferenceTableError),
    MissingManagedDispatchCallback,
    EpochExhausted(ScriptPacketStorageError),
}

impl fmt::Display for DeferredReferenceCollectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EntityNotAlive => f.write_str("entity is not alive during deferred reference collection"),
            Self::MissingManagedScriptStore => f.write_str("managed script store is not installed"),
            Self::MissingFieldMap => f.write_str("field map is not installed"),
            Self::MissingScriptLayout { script_type_id } => write!(
                f,
                "attached script type {script_type_id:#018x} is missing from the authoritative field map"
            ),
            Self::FixedFieldStorageSizeMismatch { script_type_id } => write!(
                f,
                "attached script type {script_type_id:#018x} fixed field storage has the wrong size"
            ),
            Self::MissingDynamicField { script_type_id, field } => write!(
                f,
                "attached script type {script_type_id:#018x} dynamic field {field:?} is missing"
            ),
            Self::ReferenceTable(error) => write!(f, "deferred reference collection failed: {error}"),
            Self::MissingManagedDispatchCallback => {
                f.write_str("deferred reference collection has no managed collection callback")
            }
            Self::EpochExhausted(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DeferredReferenceCollectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReferenceTable(error) => Some(error),
            Self::EpochExhausted(error) => Some(error),
            Self::EntityNotAlive
            | Self::MissingManagedScriptStore
            | Self::MissingFieldMap
            | Self::MissingScriptLayout { .. }
            | Self::FixedFieldStorageSizeMismatch { .. }
            | Self::MissingDynamicField { .. }
            | Self::MissingManagedDispatchCallback => None,
        }
    }
}

fn collect_script_roots(
    world: &World,
    entity: Entity,
    table: &ScriptReferenceTable,
) -> Result<Vec<acacia_script_fields::ReferenceRoot>, DeferredReferenceCollectionError> {
    let store = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(DeferredReferenceCollectionError::MissingManagedScriptStore)?;
    let attached = store
        .scripts_for_entity(entity)
        .filter(|(_, entry)| entry.slot().gc_handle != 0)
        .map(|(script_type_id, entry)| (script_type_id, entry.fixed_fields().to_vec()))
        .collect::<Vec<_>>();
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(DeferredReferenceCollectionError::MissingFieldMap)?;
    let dynamic_fields = store.dynamic_fields(entity);
    let mut roots = BTreeSet::new();

    for (script_type_id, fixed) in attached {
        let layout =
            field_map
                .get_by_id(script_type_id.get())
                .ok_or(DeferredReferenceCollectionError::MissingScriptLayout {
                    script_type_id: script_type_id.get(),
                })?;
        if fixed.len() != layout.blob_size as usize {
            return Err(DeferredReferenceCollectionError::FixedFieldStorageSizeMismatch {
                script_type_id: script_type_id.get(),
            });
        }

        let mut dynamic = BTreeMap::new();
        for field in &layout.dynamic_fields {
            let value = dynamic_fields
                .and_then(|fields| fields.get(layout.type_id, &field.name))
                .or_else(|| dynamic_fields.and_then(|fields| fields.get(script_type_id.get(), &field.name)));
            let bytes = if let Some(value) = value {
                value.bytes.clone()
            } else {
                layout
                    .dynamic_defaults
                    .iter()
                    .find(|default| default.name == field.name)
                    .map(|default| default.bytes.clone())
                    .ok_or_else(|| DeferredReferenceCollectionError::MissingDynamicField {
                        script_type_id: script_type_id.get(),
                        field: field.name.clone(),
                    })?
            };
            dynamic.insert(field.name.clone(), bytes);
        }
        let payload = ReferencePayload::new(fixed, dynamic);
        for root in table
            .roots_from_script_payload(script_type_id.get(), &payload)
            .map_err(DeferredReferenceCollectionError::ReferenceTable)?
        {
            roots.insert(root.id());
        }
    }

    roots
        .into_iter()
        .map(|id| table.root(id).map_err(DeferredReferenceCollectionError::ReferenceTable))
        .collect()
}

pub fn collect_deferred_script_references_from_world(
    world: &mut World,
    entity: Entity,
) -> Result<usize, DeferredReferenceCollectionError> {
    if !world.is_alive(entity) {
        return Err(DeferredReferenceCollectionError::EntityNotAlive);
    }
    if world
        .get_component::<PendingScriptFields>(entity)
        .is_some_and(|pending| !pending.is_empty())
    {
        return Ok(0);
    }
    let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
        return Ok(0);
    };
    let owner = table.owner().get();
    let roots = collect_script_roots(world, entity, &table)?;
    let mark = table
        .mark(&roots)
        .map_err(DeferredReferenceCollectionError::ReferenceTable)?;
    let required = table.iter().filter(|(id, _)| !mark.is_reachable(*id)).count();
    if required == 0 {
        return Ok(0);
    }
    if !has_managed_dispatch_callback(world) {
        return Err(DeferredReferenceCollectionError::MissingManagedDispatchCallback);
    }
    drop(table);
    let context_entity_bits = ((entity.generation() as u64) << 32) | entity.index() as u64;
    advance_reference_retirement_epoch(world).map_err(|error| {
        DeferredReferenceCollectionError::EpochExhausted(super::report_packet_epoch_exhaustion(
            context_entity_bits,
            0,
            "deferred reference collection",
            error,
        ))
    })?;
    let collected = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .expect("reference table was present before deferred collection")
        .sweep(mark)
        .map_err(DeferredReferenceCollectionError::ReferenceTable)?;
    let records = collected
        .iter()
        .map(|entry| RetirementIdentity {
            table_owner_id: owner,
            reference_id: entry.id().get(),
            concrete_type_id: entry.entry().concrete_type_id(),
            layout_id: entry.entry().layout_id().get(),
            gc_handle: entry.entry().gc_handle().0,
            reason: 0,
        })
        .collect::<Vec<_>>();
    debug_assert_eq!(records.len(), required);
    let collected_count = records.len();
    if !dispatch_reference_retirements(world, context_entity_bits, &records) {
        panic!("deferred reference retirement callback disappeared after preflight");
    }
    Ok(collected_count)
}
