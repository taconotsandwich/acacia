use acacia_core::Aabb3D;
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation3d::NavigationWorld3D;
use acacia_navigation3d::bake::{NavMeshBakeSettings3D, TiledBakeOutput, rebake_region};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

use crate::bake_tiled::{FfiNavMeshBakeSettings3D, insert_bake_tiled_output_for_builder};

use super::registry;

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn resolve_agent_type(world: &acacia_ecs::World, agent_type_id: u32) -> AgentType {
    if let Some(config) = world.get_resource::<NavigationConfig>()
        && let Some(agent) = config.agent_types.iter().find(|agent| agent.id == agent_type_id)
    {
        return agent.clone();
    }
    if let Some(nav_world) = world.get_resource::<NavigationWorld3D>()
        && let Some(agent) = nav_world.agent_types().iter().find(|agent| agent.id == agent_type_id)
    {
        return agent.clone();
    }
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
    let Some(builder) = registry::clone_builder(handle) else {
        set_last_error("invalid 3D navmesh builder handle");
        return StatusCode::InvalidHandle;
    };
    let Some(agent) = read_world(|world| resolve_agent_type(world, agent_type_id)) else {
        return no_world();
    };
    let bake_settings: NavMeshBakeSettings3D = settings.into();
    let mesh = match builder.bake(&agent, &bake_settings) {
        Ok(mesh) => mesh,
        Err(err) => {
            set_last_error(&format!("bake failed: {err}"));
            return StatusCode::InvalidArgument;
        }
    };
    write_world(|world| {
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<NavigationWorld3D>().is_none() {
            world.insert_resource(NavigationWorld3D::new());
        }
        let nav_world = world.resource_mut::<NavigationWorld3D>();
        nav_world.sync_area_costs(&costs);
        nav_world.load_navmesh(agent_type_id, mesh);
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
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
    let min = Vec3::new(dirty_min.x, dirty_min.y, dirty_min.z);
    let max = Vec3::new(dirty_max.x, dirty_max.y, dirty_max.z);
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
        let existing = world
            .get_resource::<NavigationWorld3D>()
            .and_then(|nav| nav.get_query(agent_type_id).map(|query| query.navmesh().clone()));
        (agent, existing)
    }) else {
        return no_world();
    };
    let (agent, Some(existing)) = snapshot else {
        set_last_error("no loaded 3D navmesh for agent type");
        return StatusCode::InvalidArgument;
    };
    let bake_settings: NavMeshBakeSettings3D = settings.into();
    let updated = match rebake_region(&builder, &agent, &bake_settings, &existing, Aabb3D::new(min, max)) {
        Ok(mesh) => mesh,
        Err(err) => {
            set_last_error(&format!("rebake_region failed: {err}"));
            return StatusCode::InvalidArgument;
        }
    };
    write_world(|world| {
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<NavigationWorld3D>().is_none() {
            world.insert_resource(NavigationWorld3D::new());
        }
        let nav_world = world.resource_mut::<NavigationWorld3D>();
        nav_world.sync_area_costs(&costs);
        nav_world.load_navmesh(agent_type_id, updated);
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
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
    acacia_scripting_core::abi::guard(|| {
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

        let agent = AgentType {
            id: agent_type_id,
            ..AgentType::default()
        };
        let bake_settings: NavMeshBakeSettings3D = settings.into();
        let output: TiledBakeOutput = match builder.bake_tiled(tile_size, &agent, &bake_settings) {
            Ok(o) => o,
            Err(err) => {
                set_last_error(&format!("bake_tiled failed: {err}"));
                return 0;
            }
        };

        insert_bake_tiled_output_for_builder(output)
    })
}
