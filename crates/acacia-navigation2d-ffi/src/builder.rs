use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area::{AREA_WALKABLE, MAX_AREAS};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{NavMeshBakeSettings2D, NavMeshBuilder2D, NavigationWorld2D};
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use crate::agent::vec2_from_ffi;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiNavMeshBakeSettings2D {
    pub max_verts_per_poly: u8,
    pub pad: [u8; 3],
}

struct Builders {
    next: u64,
    entries: HashMap<u64, NavMeshBuilder2D>,
}

fn builders() -> MutexGuard<'static, Builders> {
    static BUILDERS: OnceLock<Mutex<Builders>> = OnceLock::new();
    BUILDERS
        .get_or_init(|| {
            Mutex::new(Builders {
                next: 1,
                entries: HashMap::new(),
            })
        })
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn mutate(handle: u64, edit: impl FnOnce(&mut NavMeshBuilder2D)) -> bool {
    let mut registry = builders();
    let Some(builder) = registry.entries.get_mut(&handle) else {
        set_last_error("invalid 2D navmesh builder handle");
        return false;
    };
    edit(builder);
    true
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_create() -> u64 {
    acacia_scripting_core::abi::guard(|| {
        let mut registry = builders();
        let id = registry.next;
        let Some(next) = id.checked_add(1) else {
            set_last_error("2D navmesh builder handle space exhausted");
            return 0;
        };
        registry.next = next;
        registry.entries.insert(id, NavMeshBuilder2D::new());
        id
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_destroy(handle: u64) -> bool {
    acacia_scripting_core::abi::guard(|| builders().entries.remove(&handle).is_some())
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_builder_clear(handle: u64) -> bool {
    acacia_scripting_core::abi::guard(|| mutate(handle, NavMeshBuilder2D::clear))
}

unsafe fn points_from_ffi(ptr: *const FfiVec2, count: u32, minimum: usize) -> Option<Vec<Vec2>> {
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
    acacia_scripting_core::abi::guard(|| {
        let area = if area_id == u8::MAX { AREA_WALKABLE } else { area_id };
        if usize::from(area) >= MAX_AREAS {
            set_last_error("area must be below 64 or the walkable sentinel 255");
            return false;
        }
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
        let center = vec2_from_ffi(center);
        let half_extents = vec2_from_ffi(half_extents);
        if !center.is_finite()
            || !half_extents.is_finite()
            || half_extents.min_element() <= 0.0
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
        read_world(|world| {
            let root = acacia_core::Entity::from(root);
            if !world.is_alive(root) {
                set_last_error("source root entity is dead");
                return StatusCode::EntityDead;
            }
            if mutate(handle, |builder| builder.add_sources(world, root)) {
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
    acacia_scripting_core::abi::guard(|| {
        let Some(builder) = builders().entries.get(&handle).cloned() else {
            set_last_error("invalid 2D navmesh builder handle");
            return StatusCode::InvalidHandle;
        };
        write_world(|world| {
            let mut agents = world
                .get_resource::<NavigationConfig>()
                .map(|config| config.agent_types.clone())
                .unwrap_or_default();
            if agents.is_empty() {
                agents.push(AgentType::default());
            }
            let Some(agent) = agents.iter().find(|agent| agent.id == agent_type_id) else {
                set_last_error("unknown agent type for 2D navmesh bake");
                return StatusCode::InvalidArgument;
            };
            let mesh = match builder.bake(
                agent,
                &NavMeshBakeSettings2D {
                    max_verts_per_poly: settings.max_verts_per_poly,
                },
            ) {
                Ok(mesh) => mesh,
                Err(error) => {
                    set_last_error(&error.to_string());
                    return StatusCode::InvalidArgument;
                }
            };
            let costs = world
                .get_resource::<NavAreaCosts>()
                .map(|costs| costs.clone())
                .unwrap_or_default();
            if world.get_resource::<NavigationWorld2D>().is_none() {
                world.insert_resource(NavigationWorld2D::new());
            }
            let nav_world = world.resource_mut::<NavigationWorld2D>();
            nav_world.sync_area_costs(&costs);
            nav_world.load_navmesh(agent_type_id, mesh);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_bake_scene(agent_type_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| match NavigationWorld2D::bake_scene(world, agent_type_id) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
        })
        .unwrap_or_else(no_world)
    })
}
