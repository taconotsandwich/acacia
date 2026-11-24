use super::common::{FfiMeshFilter, write_mesh_filter};
use acacia_render3d::MeshFilter3D;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_filter_get(
    entity: FfiEntity,
    out: Out<'_, FfiMeshFilter>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred()
            && let Some(mesh) = acacia_scripting_core::script_commands::overlay_get_mesh_filter(e)
        {
            out.write(FfiMeshFilter { mesh });
            return StatusCode::Ok;
        }
        match world.get_component::<MeshFilter3D>(e) {
            Some(filter) => {
                out.write(FfiMeshFilter::from(filter.clone()));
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_filter_set(
    entity: FfiEntity,
    data: In<'_, FfiMeshFilter>,
) -> StatusCode {
    let ffi_filter = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_mesh_filter(e, ffi_filter.mesh);
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::Render3dCommand::SetMeshFilter {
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
