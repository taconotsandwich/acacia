use super::common::{write_mesh_filter, FfiMeshFilter};
use acacia_render3d::MeshFilter3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

/// # Safety
///
/// `out` must point to a valid, writable `FfiMeshFilter`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_filter_get(
    entity: FfiEntity,
    out: *mut FfiMeshFilter,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(mesh) = acacia_scripting_core::script_commands::overlay_get_mesh_filter(e) {
                unsafe { *out = FfiMeshFilter { mesh } };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<MeshFilter3D>(e) {
            Some(filter) => {
                unsafe { *out = FfiMeshFilter::from(filter.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no MeshFilter");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiMeshFilter`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_filter_set(
    entity: FfiEntity,
    data: *const FfiMeshFilter,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_filter = unsafe { *data };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_mesh_filter(e, ffi_filter.mesh);
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetMeshFilter {
                    entity: e,
                    data: ffi_filter,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_mesh_filter(world, e, &ffi_filter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
