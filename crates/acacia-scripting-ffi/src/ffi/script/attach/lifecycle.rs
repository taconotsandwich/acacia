use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchLifecycleEntry, ScriptDispatchControl,
};
use acacia_scripting_core::{
    FfiBool, FfiEntity, FfiScriptTypeId, ManagedScriptStore, ScriptTypeMap, StatusCode,
};

use crate::lifecycle_graph::{dispatch_lifecycle_transition, ManagedLifecycleEventWave};

mod detach;

pub use detach::{acacia_script_detach, acacia_script_detach_for_reload_from_world};

pub unsafe fn acacia_script_remove_placeholder_from_world(
    world: *mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    if world.is_null() {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    }
    let world = unsafe { &mut *world };
    let entity = acacia_core::Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let Some(entry) = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
    else {
        set_last_error("script placeholder not found on entity");
        return StatusCode::ScriptNotFound;
    };
    if entry.slot().gc_handle != 0 {
        set_last_error("live managed script must use the detach path");
        return StatusCode::InvalidHandle;
    }
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id);
    crate::systems::remove_indexed_script(world, entity, script_type_id, revisions_before);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    if let Err(error) =
        super::super::packet::script_owner_removed(world, entity_bits, script_type_id.0)
    {
        set_last_error(&format!(
            "script storage epoch exhausted while removing placeholder: {error}"
        ));
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}

#[no_mangle]
pub extern "C" fn acacia_script_set_enabled(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    enabled: FfiBool,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_enabled called entity={:?} type_id={:?} attachment_identity={:?} enabled={:?}",
        entity,
        type_id,
        attachment_identity,
        enabled
    );
    let (world, dispatch) = match with_world_mut(|world| {
        set_enabled_storage(world, entity, type_id, attachment_identity, enabled)
            .map(|dispatch| (world as *mut acacia_ecs::World, dispatch))
    }) {
        Some(Ok(result)) => result,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };
    if let Some((leading_controls, wave)) = dispatch {
        dispatch_lifecycle_transition(unsafe { &mut *world }, leading_controls, &[wave]);
    }
    StatusCode::Ok
}

fn set_enabled_storage(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    enabled: FfiBool,
) -> Result<Option<(Vec<DispatchControlBatch>, ManagedLifecycleEventWave)>, StatusCode> {
    if attachment_identity == 0 {
        set_last_error("script attachment identity must be nonzero");
        return Err(StatusCode::InvalidArgument);
    }
    let entity = acacia_core::Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let Some(types) = world.get_resource::<ScriptTypeMap>() else {
        set_last_error("no scripts on entity");
        return Err(StatusCode::ScriptNotFound);
    };
    if !types.is_registered(script_type_id) {
        set_last_error("script type not found on entity");
        return Err(StatusCode::ScriptNotFound);
    }

    let new_enabled = bool::from(enabled);
    let new_lifecycle_active = new_enabled && world.is_active_in_hierarchy(entity);
    let (gc_handle, old_enabled, old_lifecycle_active, revisions_before) = {
        let Some(store) = world.get_resource_mut::<ManagedScriptStore>() else {
            set_last_error("script not found on entity");
            return Err(StatusCode::ScriptNotFound);
        };
        let Some(entry) = store.get(entity, script_type_id) else {
            set_last_error("script not found on entity");
            return Err(StatusCode::ScriptNotFound);
        };
        if entry.slot().gc_handle == 0 {
            set_last_error("script not found on entity");
            return Err(StatusCode::ScriptNotFound);
        }
        if entry.attachment_identity() != attachment_identity {
            set_last_error("script attachment identity is stale");
            return Err(StatusCode::InvalidHandle);
        }
        let gc_handle = entry.slot().gc_handle;
        let old_lifecycle_active = entry.is_lifecycle_active();
        let revisions_before = store.revisions();
        let old_enabled = store
            .set_enabled(entity, script_type_id, new_enabled)
            .expect("script entry was checked above");
        if old_enabled != new_enabled {
            store
                .set_lifecycle_active(entity, script_type_id, new_lifecycle_active)
                .expect("script entry was checked above");
        }
        (
            gc_handle,
            old_enabled,
            old_lifecycle_active,
            revisions_before,
        )
    };
    if old_enabled == new_enabled {
        return Ok(None);
    }
    crate::systems::set_indexed_enabled(
        world,
        entity,
        script_type_id,
        new_enabled,
        revisions_before,
    );
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let entry = DispatchLifecycleEntry {
        gc_handle,
        entity_bits,
        script_type_id: script_type_id.0,
    };
    let controls = vec![DispatchControlBatch::Attachments {
        entries: vec![DispatchAttachmentEntry {
            gc_handle,
            entity_bits,
            script_type_id: script_type_id.0,
            attachment_identity,
            enabled: u8::from(new_enabled),
        }],
    }];
    let wave = match (old_lifecycle_active, new_lifecycle_active) {
        (true, false) => ManagedLifecycleEventWave::single(ScriptDispatchControl::Disable, entry),
        (false, true) => ManagedLifecycleEventWave::single(ScriptDispatchControl::Enable, entry),
        _ => ManagedLifecycleEventWave::default(),
    };
    Ok(Some((controls, wave)))
}
