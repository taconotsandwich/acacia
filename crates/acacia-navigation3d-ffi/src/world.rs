use acacia_ffi_abi::{ArgError, Out};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;

use crate::registry;
use acacia_navigation_ffi::status::{FFI_ERROR, FFI_TRUE, ffi_bool};
use acacia_navigation3d::NavigationWorld3D;

/// Register the tiled navmesh identified by `handle` with the world's
/// [`NavigationWorld3D`] so spawned dimension-owned agents of
/// `agent_type_id` pathfind against it. The handle registry and the
/// navigation world share the same `Arc<TiledNavMesh>`, so tile load/unload
/// events made through the FFI are visible to ECS agents on the next tick.
///
/// `out_replaced` gets a handle to the tiled navmesh this one replaces, which
/// the caller destroys, or 0 when there was none. Returns 1, or 255 when the
/// handle is invalid or the world has no `NavigationWorld3D`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_world_register_tiled(
    agent_type_id: u32,
    tiled_handle: u64,
    out_replaced: Out<'_, u64>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        if out_replaced.is_null() {
            report("out_replaced", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        if tiled_handle == 0 {
            set_last_error("tiled_handle must not be zero");
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(tiled_handle) else {
            set_last_error("tiled navmesh handle not found in registry");
            return FFI_ERROR;
        };
        match with_world_mut(|world| match world.get_resource_mut::<NavigationWorld3D>() {
            Some(mut nav) => {
                let replaced = nav.register_tiled_nav_mesh(agent_type_id, tiled);
                out_replaced.write(replaced.map_or(0, registry::insert_tiled));
                FFI_TRUE
            }
            None => {
                set_last_error("NavigationWorld3D resource not found");
                FFI_ERROR
            }
        }) {
            Some(ok) => ok,
            None => {
                set_last_error("no world pointer set");
                FFI_ERROR
            }
        }
    })
}

/// Unregister the tiled navmesh previously registered for `agent_type_id`
/// via [`acacia_nav3d_world_register_tiled`]. Returns `true` if an entry was
/// removed, `false` if no tiled navmesh was registered for that agent type
/// or no `NavigationWorld3D` is available.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_world_unregister_tiled(agent_type_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        match with_world_mut(|world| match world.get_resource_mut::<NavigationWorld3D>() {
            Some(mut nav) => ffi_bool(nav.unregister_tiled_nav_mesh(agent_type_id).is_some()),
            None => {
                set_last_error("NavigationWorld3D resource not found");
                FFI_ERROR
            }
        }) {
            Some(removed) => removed,
            None => {
                set_last_error("no world pointer set");
                FFI_ERROR
            }
        }
    })
}
