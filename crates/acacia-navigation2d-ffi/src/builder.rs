use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_ffi_abi::{SyncHandleTable, slice};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavigationWorld2D, engine};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};

use crate::agent::vec2_from_ffi;
use crate::bake_error;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiNavMeshBakeSettings2D {
    pub max_verts_per_poly: u8,
    pub pad: [u8; 3],
}

static BUILDERS: SyncHandleTable<NavMeshBuilder2D> = SyncHandleTable::new();

fn mutate(handle: u64, edit: impl FnOnce(&mut NavMeshBuilder2D)) -> bool {
    if BUILDERS.with_mut(handle, edit).is_some() {
        true
    } else {
        set_last_error("invalid 2D navmesh builder handle");
        false
    }
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_create() -> u64 {
    acacia_ffi_abi::guard(|| match BUILDERS.insert(NavMeshBuilder2D::new()) {
        Some(id) => id,
        None => {
            set_last_error("2D navmesh builder handle space exhausted");
            0
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_destroy(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| BUILDERS.remove(handle).is_some())
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_clear(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| mutate(handle, NavMeshBuilder2D::clear))
}

unsafe fn points_from_ffi(ptr: *const FfiVec2, count: u32, minimum: usize) -> Option<Vec<Vector2>> {
    // SAFETY: The caller forwards its readable pointer/count contract.
    let points = match unsafe { slice(ptr, count) } {
        Ok(points) => points,
        Err(error) => {
            report("points_ptr", error);
            return None;
        }
    };
    let points: Vec<_> = points.iter().copied().map(vec2_from_ffi).collect();
    if points.len() < minimum || !points.iter().all(|point| point.is_finite()) {
        set_last_error("not enough finite points for a 2D navmesh input");
        return None;
    }
    Some(points)
}

/// # Safety
/// `points_ptr` must hold `point_count` readable points, or the count is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_builder_add_outline(
    handle: u64,
    points_ptr: *const FfiVec2,
    point_count: u32,
    area_id: u8,
) -> bool {
    acacia_ffi_abi::guard(|| {
        let area = if area_id == u8::MAX {
            Ok(NavAreaId::WALKABLE)
        } else {
            NavAreaId::new(area_id)
        };
        let Ok(area) = area else {
            set_last_error("area must be below 64 or the walkable sentinel 255");
            return false;
        };
        // SAFETY: The export requires a readable pointer/count pair.
        let Some(points) = (unsafe { points_from_ffi(points_ptr, point_count, 3) }) else {
            return false;
        };
        mutate(handle, |builder| builder.add_outline(&points, area))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_add_obstacle_circle(handle: u64, center: FfiVec2, radius: f32) -> bool {
    acacia_ffi_abi::guard(|| {
        let center = vec2_from_ffi(center);
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            set_last_error("circle requires a finite center and positive finite radius");
            return false;
        }
        mutate(handle, |builder| builder.add_obstacle_circle(center, radius))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_add_obstacle_box(
    handle: u64,
    center: FfiVec2,
    half_extents: FfiVec2,
    rotation: f32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        let center = vec2_from_ffi(center);
        let half_extents = vec2_from_ffi(half_extents);
        if !center.is_finite()
            || !half_extents.is_finite()
            || half_extents.to_glam().min_element() <= 0.0
            || !rotation.is_finite()
        {
            set_last_error("box requires finite geometry and positive half extents");
            return false;
        }
        mutate(handle, |builder| {
            builder.add_obstacle_box(center, half_extents, rotation)
        })
    })
}

/// # Safety
/// `points_ptr` must hold `point_count` readable points, or the count is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_builder_add_obstacle_polygon(
    handle: u64,
    points_ptr: *const FfiVec2,
    point_count: u32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: The export requires a readable pointer/count pair.
        let Some(points) = (unsafe { points_from_ffi(points_ptr, point_count, 3) }) else {
            return false;
        };
        mutate(handle, |builder| builder.add_obstacle_polygon(&points))
    })
}

/// # Safety
/// `points_ptr` must hold `point_count` readable points, or the count is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_builder_add_obstacle_polyline(
    handle: u64,
    points_ptr: *const FfiVec2,
    point_count: u32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: The export requires a readable pointer/count pair.
        let Some(points) = (unsafe { points_from_ffi(points_ptr, point_count, 2) }) else {
            return false;
        };
        mutate(handle, |builder| builder.add_obstacle_polyline(&points))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_add_sources(handle: u64, root: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_world(|world| {
            let root = acacia_core::Entity::from(root);
            if !world.is_alive(root) {
                set_last_error("source root entity is dead");
                return StatusCode::EntityDead;
            }
            if mutate(handle, |builder| engine::builder_add_sources(builder, world, root)) {
                StatusCode::Ok
            } else {
                StatusCode::InvalidHandle
            }
        })
        .unwrap_or_else(no_world)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_bake(
    handle: u64,
    settings: FfiNavMeshBakeSettings2D,
    agent_type_id: u32,
) -> StatusCode {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        let Some(builder) = BUILDERS.with(handle, Clone::clone) else {
            set_last_error("invalid 2D navmesh builder handle");
            return StatusCode::InvalidHandle;
        };
        write_world(|world| {
            let mut agents = world
                .get_resource::<NavigationSettings>()
                .map(|config| config.agent_types.clone())
                .unwrap_or_default();
            if agents.is_empty() {
                agents.push(AgentType::default());
            }
            let Some(agent) = agents.iter().find(|agent| agent.id == agent_type_id) else {
                bake_error::keep(&BakeError2D::UnknownAgentType(agent_type_id.value()));
                return StatusCode::InvalidArgument;
            };
            let settings = NavMeshBakeSettings2D::default().with_max_verts_per_poly(settings.max_verts_per_poly);
            let mesh = match settings.and_then(|settings| engine::builder_bake(&builder, agent, &settings)) {
                Ok(mesh) => mesh,
                Err(error) => {
                    bake_error::keep(&error);
                    return StatusCode::InvalidArgument;
                }
            };
            let costs = world
                .get_resource::<NavAreaCosts>()
                .map(|costs| costs.clone())
                .unwrap_or_default();
            if world.get_resource::<NavigationWorld2D>().is_none() {
                world.insert_resource(acacia_navigation2d::engine::navigation_world_2d());
            }
            let mut nav_world = world.resource_mut::<NavigationWorld2D>();
            engine::sync_area_costs(&mut nav_world, &costs);
            engine::load_nav_mesh(&mut nav_world, agent_type_id, mesh);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_bake_scene(agent_type_id: u32) -> StatusCode {
    bake_error::bake_call(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        write_world(|world| match engine::bake_scene(world, agent_type_id) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                bake_error::keep(&error);
                StatusCode::InvalidArgument
            }
        })
        .unwrap_or_else(no_world)
    })
}
