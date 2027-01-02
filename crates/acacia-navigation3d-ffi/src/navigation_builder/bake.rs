use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation_ffi::status::{FFI_ERROR, ffi_bool};
use acacia_navigation3d::NavigationWorld3D;
use acacia_navigation3d::bake::{TiledBakeOutput, rebake_region};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiVec3, StatusCode};

use crate::bake_error;
use crate::bake_tiled::{FfiNavMeshBakeSettings3D, bake_settings, insert_bake_tiled_output_for_builder};

use super::registry;

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn resolve_agent_type(world: &acacia_ecs::World, agent_type_id: NavAgentTypeId) -> AgentType {
    if let Some(config) = world.get_resource::<NavigationSettings>()
        && let Some(agent) = config.agent_types.iter().find(|agent| agent.id == agent_type_id)
    {
        return agent.clone();
    }
    if let Some(nav_world) = world.get_resource::<NavigationWorld3D>()
        && let Some(agent) = acacia_navigation3d::engine::agent_types(&nav_world)
            .iter()
            .find(|agent| agent.id == agent_type_id)
    {
        return agent.clone();
    }
    default_agent(agent_type_id)
}

/// The agent type of an id that no settings describe.
fn default_agent(agent_type_id: NavAgentTypeId) -> AgentType {
    AgentType {
        id: agent_type_id,
        ..AgentType::default()
    }
}

/// Bake a single-mesh 3D navmesh through the builder and load it into the
/// world's [`NavigationWorld3D`] for `agent_type_id`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_bake(
    handle: u64,
    settings: FfiNavMeshBakeSettings3D,
    agent_type_id: u32,
) -> StatusCode {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        let Some(builder) = registry::clone_builder(handle) else {
            set_last_error("invalid 3D navmesh builder handle");
            return StatusCode::InvalidHandle;
        };
        let Some(agent) = read_world(|world| resolve_agent_type(world, agent_type_id)) else {
            return no_world();
        };
        let Some(bake_settings) = bake_settings(settings) else {
            return StatusCode::InvalidArgument;
        };
        let mesh = match acacia_navigation3d::engine::builder_bake(&builder, &agent, &bake_settings) {
            Ok(mesh) => mesh,
            Err(err) => {
                bake_error::keep("bake", &err);
                return StatusCode::InvalidArgument;
            }
        };
        install_nav_mesh_in_world(agent_type_id, mesh)
    })
}

/// Incrementally rebake the dirty axis-aligned region of the currently loaded
/// 3D navmesh for `agent_type_id`, installing the stitched result into
/// [`NavigationWorld3D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_rebake_region(
    handle: u64,
    settings: FfiNavMeshBakeSettings3D,
    agent_type_id: u32,
    dirty_min: FfiVec3,
    dirty_max: FfiVec3,
) -> StatusCode {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        let min = Vector3::new(dirty_min.x, dirty_min.y, dirty_min.z);
        let max = Vector3::new(dirty_max.x, dirty_max.y, dirty_max.z);
        if !(min.is_finite() && max.is_finite()) || min.x > max.x || min.y > max.y || min.z > max.z {
            set_last_error("rebake_region requires a finite dirty AABB with min <= max");
            return StatusCode::InvalidArgument;
        }
        let Some(builder) = registry::clone_builder(handle) else {
            set_last_error("invalid 3D navmesh builder handle");
            return StatusCode::InvalidHandle;
        };
        let Some(snapshot) = read_world(|world| {
            let agent = resolve_agent_type(world, agent_type_id);
            let existing = world.get_resource::<NavigationWorld3D>().as_ref().and_then(|nav| {
                acacia_navigation3d::engine::query(nav, agent_type_id).map(|query| query.nav_mesh().clone())
            });
            (agent, existing)
        }) else {
            return no_world();
        };
        let (agent, Some(existing)) = snapshot else {
            set_last_error("no loaded 3D navmesh for agent type");
            return StatusCode::InvalidArgument;
        };
        let Some(bake_settings) = bake_settings(settings) else {
            return StatusCode::InvalidArgument;
        };
        let updated = match rebake_region(
            &builder,
            &agent,
            &bake_settings,
            &existing,
            acacia_core::engine::aabb3d(min.to_glam(), max.to_glam()),
        ) {
            Ok(mesh) => mesh,
            Err(err) => {
                bake_error::keep("rebake_region", &err);
                return StatusCode::InvalidArgument;
            }
        };
        install_nav_mesh_in_world(agent_type_id, updated)
    })
}

/// Bake a tile-aware navmesh through the builder. Returns a non-zero
/// iterator handle (poll with `acacia_nav3d_bake_tiled_count` /
/// `_get_tile` / `_copy_bytes` exports) on success; 0 on error
/// (last-error is set).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_bake_tiled(
    handle: u64,
    settings: FfiNavMeshBakeSettings3D,
    tile_size: f32,
    agent_type_id: u32,
) -> u64 {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        if handle == 0 {
            set_last_error("bake_tiled requires a valid builder handle");
            return 0;
        }
        if !tile_size.is_finite() || tile_size <= 0.0 {
            set_last_error("bake_tiled tile_size must be positive and finite");
            return 0;
        }

        // Clone the builder under the registry lock so we release it before the
        // (potentially long) bake runs. The bake pipeline is pure and Send so
        // the clone is fine -- it shares no mutable state.
        let Some(builder) = registry::clone_builder(handle) else {
            set_last_error("nav builder handle not found in registry");
            return 0;
        };

        let agent = read_world(|world| resolve_agent_type(world, agent_type_id))
            .unwrap_or_else(|| default_agent(agent_type_id));
        let Some(bake_settings) = bake_settings(settings) else {
            return 0;
        };
        let output: TiledBakeOutput =
            match acacia_navigation3d::engine::builder_bake_tiled(&builder, tile_size, &agent, &bake_settings) {
                Ok(o) => o,
                Err(err) => {
                    bake_error::keep("bake_tiled", &err);
                    return 0;
                }
            };

        insert_bake_tiled_output_for_builder(output)
    })
}

fn install_nav_mesh_in_world(agent_type_id: NavAgentTypeId, mesh: acacia_navigation3d::NavMesh3D) -> StatusCode {
    write_world(|world| {
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<NavigationWorld3D>().is_none() {
            world.insert_resource(acacia_navigation3d::engine::navigation_world_3d());
        }
        let mut nav_world = world.resource_mut::<NavigationWorld3D>();
        acacia_navigation3d::engine::sync_area_costs(&mut nav_world, &costs);
        acacia_navigation3d::engine::load_nav_mesh(&mut nav_world, agent_type_id, mesh);
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

/// Start an asynchronous single-mesh 3D navmesh bake on a background thread.
/// Returns a non-zero bake handle (poll with `acacia_nav3d_bake_handle_*`),
/// or `0` on invalid handle or missing world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_bake_async(
    handle: u64,
    settings: FfiNavMeshBakeSettings3D,
    agent_type_id: u32,
) -> u64 {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        let Some(builder) = registry::clone_builder(handle) else {
            set_last_error("invalid 3D navmesh builder handle");
            return 0;
        };
        let Some(agent) = read_world(|world| resolve_agent_type(world, agent_type_id)) else {
            set_last_error("no world pointer set");
            return 0;
        };
        let Some(bake_settings) = bake_settings(settings) else {
            return 0;
        };
        let bake_handle = acacia_navigation3d::engine::builder_bake_async(&builder, &agent, &bake_settings);
        let id = registry::insert_async_bake(agent_type_id, bake_handle);
        if id == 0 {
            set_last_error("failed to register async bake handle");
        }
        id
    })
}

/// Whether the async bake identified by `bake_handle` has finished.
/// Returns `1` if complete, `0` if pending, `255` on invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_handle_is_complete(bake_handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        let Some(complete) = registry::with_async_bake_mut(bake_handle, |entry| entry.handle.is_complete()) else {
            set_last_error("invalid async bake handle");
            return FFI_ERROR;
        };
        ffi_bool(complete)
    })
}

/// Consume a completed async bake handle and install the baked mesh into
/// [`NavigationWorld3D`]. Removes the handle once consumed (whether ok or err).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_handle_try_take(bake_handle: u64) -> StatusCode {
    bake_error::bake_call(|| {
        let outcome = registry::with_async_bake_mut(bake_handle, |entry| {
            entry.handle.try_take().map(|res| (entry.agent_type_id, res))
        });
        let Some(maybe_result) = outcome else {
            set_last_error("invalid async bake handle");
            return StatusCode::InvalidHandle;
        };
        let Some((agent_type_id, result)) = maybe_result else {
            set_last_error("async bake is still pending");
            return StatusCode::InternalError;
        };
        let _ = registry::remove_async_bake(bake_handle);
        match result {
            Ok(mesh) => install_nav_mesh_in_world(agent_type_id, mesh),
            Err(err) => {
                bake_error::keep("bake_async", &err);
                StatusCode::InvalidArgument
            }
        }
    })
}

/// Destroy an async bake handle (e.g. on cancellation). No-op if invalid or
/// already consumed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_handle_destroy(bake_handle: u64) {
    acacia_ffi_abi::guard(|| {
        if bake_handle == 0 {
            return;
        }
        let _ = registry::remove_async_bake(bake_handle);
    });
}
