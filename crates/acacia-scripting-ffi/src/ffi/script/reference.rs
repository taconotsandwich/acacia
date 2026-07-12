use std::collections::{BTreeMap, BTreeSet};

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::managed_dispatch::{
    advance_reference_retirement_epoch, dispatch_reference_retirements,
    has_managed_dispatch_callback,
};
use acacia_scripting_core::script_packet::RetirementIdentity;
use acacia_scripting_core::{
    DynamicScriptFields, PendingScriptFields, ReferencePayload, ScriptReferenceTable, ScriptTypeMap,
};

fn collect_script_roots(
    world: &World,
    entity: Entity,
    table: &ScriptReferenceTable,
) -> Result<Vec<acacia_scripting_core::ReferenceRoot>, String> {
    let script_types = world
        .get_resource::<ScriptTypeMap>()
        .ok_or_else(|| "script type map is not installed".to_owned())?;
    let attached = script_types
        .iter_script_components()
        .filter_map(|(component_id, script_type_id)| {
            world.has_component_by_id(entity, *component_id).then_some((
                *script_type_id,
                script_types.field_blob_component_id(*script_type_id),
            ))
        })
        .collect::<Vec<_>>();
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or_else(|| "field map is not installed".to_owned())?;
    let dynamic_fields = world.get_component::<DynamicScriptFields>(entity);
    let mut roots = BTreeSet::new();

    for (script_type_id, blob_component_id) in attached {
        let layout = field_map.get_by_id(script_type_id.0).ok_or_else(|| {
            format!(
                "attached script type {:#018x} is missing from the authoritative field map",
                script_type_id.0
            )
        })?;
        let mut fixed = vec![0; layout.blob_size as usize];
        if !fixed.is_empty() {
            let component_id = blob_component_id.ok_or_else(|| {
                format!(
                    "attached script type {:#018x} has no fixed field blob component",
                    script_type_id.0
                )
            })?;
            let copied = unsafe {
                world.get_component_bytes_by_id(
                    entity,
                    component_id,
                    fixed.as_mut_ptr(),
                    fixed.len(),
                )
            };
            if copied != Some(fixed.len()) {
                return Err(format!(
                    "attached script type {:#018x} fixed field blob is missing",
                    script_type_id.0
                ));
            }
        }

        let mut dynamic = BTreeMap::new();
        for field in &layout.dynamic_fields {
            let value = dynamic_fields
                .and_then(|fields| fields.get(layout.type_id, &field.name))
                .or_else(|| {
                    dynamic_fields.and_then(|fields| fields.get(script_type_id.0, &field.name))
                });
            let bytes = if let Some(value) = value {
                value.bytes.clone()
            } else {
                layout
                    .dynamic_defaults
                    .iter()
                    .find(|default| default.name == field.name)
                    .map(|default| default.bytes.clone())
                    .ok_or_else(|| {
                        format!(
                            "attached script type {:#018x} dynamic field {:?} is missing",
                            script_type_id.0, field.name
                        )
                    })?
            };
            dynamic.insert(field.name.clone(), bytes);
        }
        let payload = ReferencePayload::new(fixed, dynamic);
        for root in table
            .roots_from_script_payload(script_type_id.0, &payload)
            .map_err(|error| error.to_string())?
        {
            roots.insert(root.id());
        }
    }

    roots
        .into_iter()
        .map(|id| table.root(id).map_err(|error| error.to_string()))
        .collect()
}

pub fn collect_deferred_script_references_from_world(
    world: &mut World,
    entity: Entity,
) -> Result<usize, String> {
    if !world.is_alive(entity) {
        return Err("entity is not alive during deferred reference collection".to_owned());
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
    let roots = collect_script_roots(world, entity, table)?;
    let mark = table
        .mark(&roots)
        .map_err(|error| format!("deferred reference collection failed: {error}"))?;
    let required = table
        .iter()
        .filter(|(id, _)| !mark.is_reachable(*id))
        .count();
    if required == 0 {
        return Ok(0);
    }
    if !has_managed_dispatch_callback(world) {
        return Err("deferred reference collection has no managed collection callback".to_owned());
    }
    let context_entity_bits = ((entity.generation() as u64) << 32) | entity.index() as u64;
    advance_reference_retirement_epoch(world).map_err(|error| {
        super::report_packet_epoch_exhaustion(
            context_entity_bits,
            0,
            "deferred reference collection",
            error,
        )
    })?;
    let collected = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .expect("reference table was present before deferred collection")
        .sweep(mark)
        .map_err(|error| format!("deferred reference collection failed: {error}"))?;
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
