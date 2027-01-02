use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::world::World;

use crate::managed_dispatch::{
    advance_reference_retirement_epoch, dispatch_reference_retirements, has_managed_dispatch_callback,
};
use crate::script_packet::RetirementIdentity;
use acacia_ecs::IncludeInactive;
use acacia_script_fields::ScriptReferenceTable;

pub fn fire_entity_reference_teardown(
    world: &mut World,
    entity: Entity,
) -> Result<(), acacia_script_fields::reference_table::table_tail::ReferenceTableError> {
    let (owner, required) = {
        let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
            return Ok(());
        };
        (table.owner().value(), table.preflight_drain_gc_handles()?)
    };
    require_retirement_dispatcher(world, required);
    if required != 0 {
        advance_reference_retirement_epoch(world)
            .map_err(|_| acacia_script_fields::reference_table::table_tail::ReferenceTableError::RevisionExhausted)?;
    }
    let records = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .expect("reference table disappeared after retirement preflight")
        .drain_gc_handles()?
        .into_iter()
        .map(|drained| RetirementIdentity {
            table_owner_id: owner,
            reference_id: drained.id().value(),
            concrete_type_id: drained.concrete_type_id(),
            layout_id: drained.layout_id().value(),
            gc_handle: drained.gc_handle().0,
            reason: 2,
        })
        .collect::<Vec<_>>();
    debug_assert_eq!(records.len(), required);
    if !world.remove_component::<ScriptReferenceTable>(entity) {
        panic!("script reference table disappeared during entity teardown");
    }
    dispatch_reference_batches(world, vec![(entity, records)]);
    Ok(())
}

pub fn drain_all_reference_handles(
    world: &mut World,
) -> Result<usize, acacia_script_fields::reference_table::table_tail::ReferenceTableError> {
    let mut planned = Vec::new();
    let mut preflight_error = None;
    world.for_each_component_mut::<ScriptReferenceTable>(IncludeInactive, |entity, table| {
        if preflight_error.is_some() {
            return;
        }
        match table.preflight_drain_gc_handles() {
            Ok(required) if required != 0 => planned.push((entity, required)),
            Ok(_) => {}
            Err(error) => preflight_error = Some(error),
        }
    });
    if let Some(error) = preflight_error {
        return Err(error);
    }
    let count = planned.iter().map(|(_, required)| *required).sum();
    require_retirement_dispatcher(world, count);
    if count != 0 {
        advance_reference_retirement_epoch(world)
            .map_err(|_| acacia_script_fields::reference_table::table_tail::ReferenceTableError::RevisionExhausted)?;
    }

    let mut batches = Vec::with_capacity(planned.len());
    for (entity, required) in planned {
        let mut table = world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .expect("reference table disappeared after retirement preflight");
        let owner = table.owner().value();
        let records = table
            .drain_gc_handles()?
            .into_iter()
            .map(|drained| RetirementIdentity {
                table_owner_id: owner,
                reference_id: drained.id().value(),
                concrete_type_id: drained.concrete_type_id(),
                layout_id: drained.layout_id().value(),
                gc_handle: drained.gc_handle().0,
                reason: 4,
            })
            .collect::<Vec<_>>();
        debug_assert_eq!(records.len(), required);
        batches.push((entity, records));
    }
    dispatch_reference_batches(world, batches);
    Ok(count)
}

pub fn discard_all_reference_handles(world: &mut World) -> usize {
    let mut tables = Vec::new();
    world.for_each_component::<ScriptReferenceTable>(IncludeInactive, |entity, table| {
        let handles = table
            .iter()
            .filter(|(_, entry)| entry.gc_handle() != acacia_script_fields::reference_table::GCHandle(0))
            .count();
        tables.push((entity, handles));
    });
    let mut discarded = 0usize;
    for (entity, handles) in tables {
        discarded = discarded
            .checked_add(handles)
            .expect("discarded script reference handle count overflow");
        let _ = world.remove_component::<ScriptReferenceTable>(entity);
    }
    discarded
}

fn dispatch_reference_batches(world: &mut World, batches: Vec<(Entity, Vec<RetirementIdentity>)>) {
    if batches.iter().all(|(_, records)| records.is_empty()) {
        return;
    }
    for (entity, records) in batches {
        if records.is_empty() {
            continue;
        }
        if !dispatch_reference_retirements(world, entity_bits(entity), &records) {
            panic!("script reference retirement dispatch callback disappeared");
        }
    }
}

fn require_retirement_dispatcher(world: &World, count: usize) {
    if count != 0 && !has_managed_dispatch_callback(world) {
        panic!("nonzero script reference handles have no managed dispatch callback");
    }
}

fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | entity.index() as u64
}
