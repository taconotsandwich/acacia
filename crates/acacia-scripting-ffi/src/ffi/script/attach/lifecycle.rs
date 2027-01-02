use acacia_core::engine::EntityBits;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_active_world;
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_commands::CommandStatusScope;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchFixedBlob, DispatchLifecycleEntry, ScriptDispatchControl,
};
use acacia_scripting_core::script_teardown::is_script_attachment_retiring;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiScriptTypeId, ManagedScriptStore, ScriptTypeMap, StatusCode};

use crate::lifecycle_graph::{ManagedLifecycleEventWave, dispatch_lifecycle_transition};

mod detach;

pub use detach::{acacia_script_detach, acacia_script_detach_for_reload_from_world, acacia_script_detach_from_world};

struct EnabledDispatch {
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
    old_enabled: bool,
    old_lifecycle_active: bool,
    leading_controls: Vec<DispatchControlBatch>,
    wave: ManagedLifecycleEventWave,
}

pub fn acacia_script_remove_placeholder_from_world(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    let entity = acacia_core::Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let (attachment_identity, revisions_before) = {
        let store = world.resource::<ManagedScriptStore>();
        let Some(entry) = store.get(entity, script_type_id) else {
            set_last_error("script placeholder not found on entity");
            return StatusCode::ScriptNotFound;
        };
        if entry.slot().gc_handle != 0 {
            set_last_error("live managed script must use the detach path");
            return StatusCode::InvalidHandle;
        }
        (entry.attachment_identity(), store.revisions())
    };
    world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id);
    acacia_scripting_core::managed_component::remove(world, entity, script_type_id);
    crate::systems::remove_indexed_script(world, entity, script_type_id, revisions_before);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    if let Err(error) =
        super::super::packet::script_owner_removed(world, entity_bits, script_type_id.value(), attachment_identity)
    {
        set_last_error(&format!(
            "script storage epoch exhausted while removing placeholder: {error}"
        ));
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}

/// Read an exact managed attachment's ECS enable state.
///
/// # Safety
/// `out_enabled` must be null or point to writable `FfiBool` storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_get_enabled(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    out_enabled: *mut FfiBool,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_enabled.is_null() || attachment_identity == 0 {
            set_last_error("enabled output and attachment identity must be valid");
            return StatusCode::InvalidArgument;
        }
        acacia_scripting_core::ffi::access::read_world(|world| {
            let entity = acacia_core::Entity::from(entity);
            if !world.is_alive(entity) {
                return StatusCode::EntityDead;
            }
            let script_type = ScriptTypeId::from(type_id);
            let Some(store) = world.get_resource::<ManagedScriptStore>() else {
                return StatusCode::ScriptNotFound;
            };
            let Some(entry) = store.get(entity, script_type) else {
                return StatusCode::ScriptNotFound;
            };
            if entry.slot().gc_handle == 0 {
                return StatusCode::ScriptNotFound;
            }
            if entry.attachment_identity() != attachment_identity {
                return StatusCode::InvalidHandle;
            }
            // SAFETY: `out_enabled` was rejected above when null, and the `# Safety` contract makes any
            // non-null value point to writable `FfiBool` storage owned by the managed caller for this
            // call. `FfiBool` is a `repr(transparent)` u8, so the store has no alignment requirement
            // beyond the pointer itself.
            unsafe {
                *out_enabled = acacia_scripting_core::managed_component::is_enabled(world, entity, script_type).into();
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_set_enabled(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    enabled: FfiBool,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        CommandStatusScope::capture(|| {
            tracing::trace!(
                "acacia_script_set_enabled called entity={:?} type_id={:?} attachment_identity={:?} enabled={:?}",
                entity,
                type_id,
                attachment_identity,
                enabled
            );
            with_active_world(|world| {
                let dispatch = match set_enabled_storage(world, entity, type_id, attachment_identity, enabled) {
                    Ok(dispatch) => dispatch,
                    Err(status) => return status,
                };
                if let Some(mut dispatch) = dispatch {
                    let leading_controls = std::mem::take(&mut dispatch.leading_controls);
                    let wave = std::mem::take(&mut dispatch.wave);
                    let accepted = dispatch_lifecycle_transition(world, leading_controls, &[wave]);
                    if !accepted {
                        rollback_enabled_storage(world, &dispatch);
                        set_last_error("managed script enabled lifecycle dispatch was rejected");
                        return StatusCode::InternalError;
                    }
                }
                StatusCode::Ok
            })
            .unwrap_or_else(|| {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            })
        })
    })
}

fn set_enabled_storage(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    enabled: FfiBool,
) -> Result<Option<EnabledDispatch>, StatusCode> {
    if attachment_identity == 0 {
        set_last_error("script attachment identity must be nonzero");
        return Err(StatusCode::InvalidArgument);
    }
    let entity = acacia_core::Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if crate::systems::is_entity_retiring(world, entity) {
        set_last_error("entity is retiring");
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
    drop(types);

    if crate::systems::is_script_retiring(world, entity, script_type_id)
        || is_script_attachment_retiring(world, entity, script_type_id, attachment_identity)
    {
        set_last_error("script is retiring");
        return Err(StatusCode::ScriptNotFound);
    }

    let new_enabled = bool::from(enabled);
    let (gc_handle, old_enabled, old_lifecycle_active, fixed_blob) = {
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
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
        (
            gc_handle,
            acacia_scripting_core::managed_component::is_enabled(world, entity, script_type_id),
            old_lifecycle_active,
            DispatchFixedBlob::from(entry.fixed_fields_slot()),
        )
    };
    if old_enabled == new_enabled {
        return Ok(None);
    }
    if !acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        || acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world)
    {
        set_last_error("managed script lifecycle dispatcher is unavailable");
        return Err(StatusCode::InternalError);
    }
    let new_lifecycle_active = new_enabled && world.is_active_in_hierarchy(entity);
    acacia_scripting_core::managed_component::set_enabled(world, entity, script_type_id, new_enabled)
        .expect("script attachment must have an ECS component");
    let revisions_before = {
        let mut store = world.resource_mut::<ManagedScriptStore>();
        let revisions_before = store.revisions();
        store
            .set_lifecycle_active(entity, script_type_id, new_lifecycle_active)
            .expect("script entry was checked above");
        revisions_before
    };
    crate::systems::set_indexed_enabled(world, entity, script_type_id, new_enabled, revisions_before);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let entry = DispatchLifecycleEntry {
        gc_handle,
        entity_bits,
        script_type_id: script_type_id.value(),
    };
    let controls = vec![DispatchControlBatch::Attachments {
        entries: vec![DispatchAttachmentEntry {
            gc_handle,
            entity_bits,
            script_type_id: script_type_id.value(),
            attachment_identity,
            enabled: u8::from(new_enabled),
            fixed_blob,
        }],
    }];
    let wave = match (old_lifecycle_active, new_lifecycle_active) {
        (true, false) => ManagedLifecycleEventWave::single(ScriptDispatchControl::Disable, entry),
        (false, true) => ManagedLifecycleEventWave::single(ScriptDispatchControl::Enable, entry),
        _ => ManagedLifecycleEventWave::default(),
    };
    Ok(Some(EnabledDispatch {
        entity,
        script_type_id,
        attachment_identity,
        old_enabled,
        old_lifecycle_active,
        leading_controls: controls,
        wave,
    }))
}

fn rollback_enabled_storage(world: &mut acacia_ecs::World, dispatch: &EnabledDispatch) {
    let exact_attachment = world.get_resource::<ManagedScriptStore>().is_some_and(|store| {
        store
            .get(dispatch.entity, dispatch.script_type_id)
            .is_some_and(|entry| entry.attachment_identity() == dispatch.attachment_identity)
    });
    if !exact_attachment {
        return;
    }
    acacia_scripting_core::managed_component::set_enabled(
        world,
        dispatch.entity,
        dispatch.script_type_id,
        dispatch.old_enabled,
    )
    .expect("validated script attachment must have an ECS component");
    let revisions_before = {
        let mut store = world.resource_mut::<ManagedScriptStore>();
        let revisions_before = store.revisions();
        store
            .set_lifecycle_active(dispatch.entity, dispatch.script_type_id, dispatch.old_lifecycle_active)
            .expect("validated script attachment disappeared");
        revisions_before
    };
    crate::systems::set_indexed_enabled(
        world,
        dispatch.entity,
        dispatch.script_type_id,
        dispatch.old_enabled,
        revisions_before,
    );
}
