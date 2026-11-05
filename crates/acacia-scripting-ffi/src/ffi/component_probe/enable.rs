use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::script_commands::{self, CoreCommand};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

fn resolve(world: &World, entity: Entity, kind: u32) -> Result<ComponentTypeId, StatusCode> {
    if !world.is_alive(entity) {
        return Err(StatusCode::EntityDead);
    }
    match super::resolve_component(world, entity, kind) {
        Some((id, true)) if world.component_is_enableable(id) => Ok(id),
        Some((_, true)) => Err(StatusCode::InvalidArgument),
        Some((_, false)) => Err(StatusCode::ComponentNotFound),
        None => Err(StatusCode::InvalidArgument),
    }
}

fn report(status: StatusCode) -> StatusCode {
    match status {
        StatusCode::EntityDead => set_last_error("entity is not alive"),
        StatusCode::ComponentNotFound => set_last_error("entity does not have requested component"),
        StatusCode::InvalidArgument => {
            set_last_error("component kind is unknown or does not support enablement")
        }
        StatusCode::InternalError => set_last_error("no world pointer set"),
        _ => {}
    }
    status
}

/// Read the component's own enable bit, independently of node activity.
///
/// # Safety
/// `out_enabled` must be null or point to writable `FfiBool` storage.
#[unsafe(no_mangle)]
#[expect(
    clippy::disallowed_methods,
    reason = "the component enable FFI reads the raw enable bit"
)]
pub unsafe extern "C" fn acacia_component_get_enabled(
    entity: FfiEntity,
    kind: u32,
    out_enabled: *mut FfiBool,
) -> StatusCode {
    if out_enabled.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let entity = Entity::from(entity);
    let result = access::read_world(|world| {
        let id = resolve(world, entity, kind)?;
        let enabled = if script_commands::is_deferred() {
            script_commands::overlay_get_component_enabled(entity, id)
        } else {
            None
        }
        .unwrap_or_else(|| world.is_instance_enabled_by_id(entity, id, 0));
        Ok(enabled)
    })
    .unwrap_or(Err(StatusCode::InternalError));
    match result {
        Ok(enabled) => {
            unsafe {
                *out_enabled = enabled.into();
            }
            StatusCode::Ok
        }
        Err(status) => report(status),
    }
}

/// Set a component's own enable bit at the callback flush barrier.
#[unsafe(no_mangle)]
#[expect(
    clippy::disallowed_methods,
    reason = "the component enable FFI reads the raw enable bit"
)]
pub extern "C" fn acacia_component_set_enabled(
    entity: FfiEntity,
    kind: u32,
    enabled: FfiBool,
) -> StatusCode {
    let entity = Entity::from(entity);
    let enabled = bool::from(enabled);
    let result = if script_commands::is_deferred() {
        access::read_world(|world| {
            let id = resolve(world, entity, kind)?;
            let current = script_commands::overlay_get_component_enabled(entity, id)
                .unwrap_or_else(|| world.is_instance_enabled_by_id(entity, id, 0));
            if current != enabled {
                script_commands::overlay_record_component_enabled(entity, id, enabled);
                access::enqueue(CoreCommand::SetComponentEnabled {
                    entity,
                    component_id: id,
                    enabled,
                });
            }
            Ok(())
        })
    } else {
        access::write_world(|world| {
            let id = resolve(world, entity, kind)?;
            world.set_instance_enabled_by_id(entity, id, 0, enabled);
            Ok(())
        })
    };
    report(
        result
            .unwrap_or(Err(StatusCode::InternalError))
            .err()
            .unwrap_or(StatusCode::Ok),
    )
}
