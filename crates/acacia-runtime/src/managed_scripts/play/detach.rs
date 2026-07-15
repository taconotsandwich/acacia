use super::cleanup::{
    managed_play_exit, run_detach_attempts, ManagedPlayExitCleanup, ManagedPlayExitGuard,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ManagedDetachIntent {
    pub(super) entity: acacia_core::Entity,
    pub(super) entity_bits: u64,
    pub(super) script_type_id: acacia_scripting_core::ScriptTypeId,
    pub(super) is_live: bool,
}

pub(super) fn managed_entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

pub(super) fn collect_managed_detach_intents(
    world: &acacia_ecs::World,
) -> Option<Vec<ManagedDetachIntent>> {
    let store = world.get_resource::<acacia_scripting_core::ManagedScriptStore>()?;
    let script_types = world.get_resource::<acacia_scripting_core::ScriptTypeMap>();
    let mut intents = store
        .iter()
        .map(|(entity, script_type_id, entry)| ManagedDetachIntent {
            entity,
            entity_bits: managed_entity_bits(entity),
            script_type_id,
            is_live: entry.slot().gc_handle != 0,
        })
        .collect::<Vec<_>>();
    intents.sort_by_key(|intent| {
        match script_types.and_then(|script_types| {
            script_types.dispatch_registration_index(intent.script_type_id)
        }) {
            Some(index) => (false, u64::from(index), 0),
            None => (true, 0, intent.script_type_id.0),
        }
    });
    Some(intents)
}

pub(super) fn preflight_live_managed_scripts(
    world: &acacia_ecs::World,
    scripts: impl IntoIterator<
        Item = (
            acacia_core::Entity,
            u64,
            acacia_scripting_core::ScriptTypeId,
        ),
    >,
    require_registered: bool,
) -> Result<(), String> {
    let store = world.get_resource::<acacia_scripting_core::ManagedScriptStore>();
    let script_types = world.get_resource::<acacia_scripting_core::ScriptTypeMap>();
    let mut seen = std::collections::HashSet::new();
    for (entity, entity_bits, script_type_id) in scripts {
        if !seen.insert((entity, script_type_id)) {
            return Err(format!(
                "duplicate managed script detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if entity_bits != managed_entity_bits(entity) {
            return Err(format!(
                "managed script detach entity identity changed for entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if !world.is_alive(entity) {
            return Err(format!(
                "managed script detach entity is dead entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if require_registered {
            let script_types = script_types
                .ok_or_else(|| "no managed script type registry is loaded".to_string())?;
            if !script_types.is_registered(script_type_id) {
                return Err(format!(
                    "live managed script type {:#x} is not registered",
                    script_type_id.0
                ));
            }
        }
        let entry = store
            .and_then(|store| store.get(entity, script_type_id))
            .ok_or_else(|| {
                format!(
                    "managed script disappeared before detach entity={entity_bits:#x} type={:#x}",
                    script_type_id.0
                )
            })?;
        if entry.slot().gc_handle == 0 {
            return Err(format!(
                "managed script is no longer live before detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
        if entry.slot().entity_bits != entity_bits {
            return Err(format!(
                "managed script slot entity mismatch before detach entity={entity_bits:#x} type={:#x}",
                script_type_id.0
            ));
        }
    }
    Ok(())
}

pub(super) fn detach_all_managed_scripts(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let Some(scripts) = collect_managed_detach_intents(world) else {
        return Ok(0);
    };

    if scripts.is_empty() {
        ManagedPlayExitGuard::new(
            world as *mut _,
            ManagedPlayExitCleanup::RemoveAllStorage,
            managed_play_exit(world),
        )
        .finish()?;
        return Ok(0);
    }

    preflight_live_managed_scripts(
        world,
        scripts
            .iter()
            .filter(|intent| intent.is_live)
            .map(|intent| (intent.entity, intent.entity_bits, intent.script_type_id)),
        false,
    )?;
    let exit = managed_play_exit(world);
    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        return Err("failed to enter world pointer while detaching managed scripts".to_string());
    };

    run_detach_attempts(
        world as *mut _,
        ManagedPlayExitCleanup::RemoveAllStorage,
        &scripts,
        exit,
        |world, intent| {
            if !intent.is_live {
                let removed = unsafe { &mut *world }
                    .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
                    .remove(intent.entity, intent.script_type_id);
                if removed.is_none() {
                    return Err(format!(
                        "managed script placeholder disappeared before cleanup entity={:#x} type={:#x}",
                        intent.entity_bits, intent.script_type_id.0
                    ));
                }
                return Ok(());
            }
            let status = acacia_scripting::ffi::script::acacia_script_detach(
                acacia_scripting::types::FfiEntity(intent.entity_bits),
                acacia_scripting::types::FfiScriptTypeId(intent.script_type_id.0),
            );
            if status != acacia_scripting::StatusCode::Ok {
                return Err(format!(
                    "failed to detach managed script entity={:#x} type={:#x}: {status:?}",
                    intent.entity_bits, intent.script_type_id.0
                ));
            }
            Ok(())
        },
    )
}
