use acacia_core::Entity;
use acacia_ecs::World;
use acacia_physics2d::components::WorldId2D;
use acacia_physics2d::queries::{
    OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D,
};
use acacia_physics2d::resources::{PhysicsWorld2D, PhysicsWorlds2D};
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode, report};
use std::mem::MaybeUninit;

use super::types::{
    FfiPhysicsQuery2D, FfiRaycastHit2D, invalid_ffi, nonzero_vec2_from_ffi_checked,
    require_non_negative, require_positive, require_positive_vec2, vec2_from_ffi_checked,
    vec2_to_ffi,
};

fn trigger_mode_2d_from_ffi(value: u8) -> Result<QueryTriggerMode2D, StatusCode> {
    match value {
        0 => Ok(QueryTriggerMode2D::UseGlobal),
        1 => Ok(QueryTriggerMode2D::Ignore),
        2 => Ok(QueryTriggerMode2D::Collide),
        3 => invalid_ffi("QueryTriggerMode.Only is not supported by 2D physics queries"),
        _ => invalid_ffi("invalid QueryTriggerMode2D"),
    }
}

fn validate_query_2d(query: FfiPhysicsQuery2D) -> Result<(), StatusCode> {
    trigger_mode_2d_from_ffi(query.trigger_mode).map(|_| ())
}

fn query_from_ffi(_world: &World, query: FfiPhysicsQuery2D) -> Result<PhysicsQuery2D, StatusCode> {
    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(query.layer_mask)
    };
    let trigger_mode = trigger_mode_2d_from_ffi(query.trigger_mode)?;
    let ignore = if query.has_ignore != 0 {
        Some(Entity::from(FfiEntity(query.ignore_entity)))
    } else {
        None
    };
    Ok(PhysicsQuery2D {
        layers,
        trigger_mode,
        ignore,
    })
}

fn hit_to_ffi(hit: PhysicsHit2D) -> FfiRaycastHit2D {
    FfiRaycastHit2D {
        point: vec2_to_ffi(hit.point),
        normal: vec2_to_ffi(hit.normal),
        distance: hit.distance,
        _padding: 0,
        entity: FfiEntity::from(hit.entity).0,
    }
}

fn overlap_to_ffi(hit: OverlapHit2D) -> FfiEntity {
    FfiEntity::from(hit.entity)
}

/// Writes as many `values` as fit into `out` and returns how many it wrote.
fn write_prefix<T>(out: &mut [MaybeUninit<T>], values: impl IntoIterator<Item = T>) -> i32 {
    // `out` came from an `i32` length, so the count fits.
    out.iter_mut()
        .zip(values)
        .map(|(slot, value)| slot.write(value))
        .count() as i32
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

fn with_physics_world<R>(world_id: u32, f: impl FnOnce(&World, &PhysicsWorld2D) -> R) -> Option<R> {
    with_world(|world| {
        let worlds = world.get_resource::<PhysicsWorlds2D>()?;
        let pw = worlds.get(WorldId2D(world_id))?;
        Some(f(world, pw))
    })
    .flatten()
}

/// Cast a 2D ray in `world_id` and return the closest hit. A null `out_hit`
/// is reported and answers `FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_2d_raycast(
    world_id: u32,
    origin: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: Out<'_, FfiRaycastHit2D>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }
    let origin = match vec2_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.raycast(origin, direction, max_dist, q)
    });
    if let Some(Some(hit)) = result {
        out_hit.write(hit_to_ffi(hit));
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a 2D ray and collect all hits.
///
/// # Safety
///
/// Unless `buf_len` is zero, `out_buf` must point to `buf_len` writable
/// `FfiRaycastHit2D` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_raycast_all(
    world_id: u32,
    origin: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiRaycastHit2D,
    buf_len: i32,
) -> i32 {
    let origin = match vec2_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if out.is_empty() {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.raycast_all(origin, direction, max_dist, q)
    });
    match hits {
        Some(hits) => write_prefix(out, hits.into_iter().map(hit_to_ffi)),
        None => 0,
    }
}

/// Cast a 2D circle along a direction.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_2d_shapecast_circle(
    world_id: u32,
    origin: FfiVec2,
    angle: f32,
    radius: f32,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: Out<'_, FfiRaycastHit2D>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }
    let origin = match vec2_from_ffi_checked(origin, "circlecast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if !angle.is_finite() {
        set_last_error("circlecast angle must be finite");
        return FfiBool::FALSE;
    }
    let radius = match require_positive(radius, "circlecast radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "circlecast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.shapecast(
            QueryShape2D::Circle { radius },
            origin,
            angle,
            direction,
            max_dist,
            q,
        )
    });
    if let Some(Some(hit)) = result {
        out_hit.write(hit_to_ffi(hit));
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a 2D (rotated) box along a direction.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_2d_shapecast_box(
    world_id: u32,
    origin: FfiVec2,
    angle: f32,
    half_extents: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: Out<'_, FfiRaycastHit2D>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }
    let origin = match vec2_from_ffi_checked(origin, "boxcast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if !angle.is_finite() {
        set_last_error("boxcast angle must be finite");
        return FfiBool::FALSE;
    }
    let half_extents = match require_positive_vec2(half_extents, "boxcast half extents") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "boxcast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.shapecast(
            QueryShape2D::Box { half_extents },
            origin,
            angle,
            direction,
            max_dist,
            q,
        )
    });
    if let Some(Some(hit)) = result {
        out_hit.write(hit_to_ffi(hit));
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Find all entities whose colliders overlap a circle.
///
/// # Safety
///
/// Unless `buf_len` is zero, `out_buf` must point to `buf_len` writable
/// `FfiEntity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_overlap_circle(
    world_id: u32,
    center: FfiVec2,
    radius: f32,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec2_from_ffi_checked(center, "circle center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let radius = match require_positive(radius, "circle radius") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if out.is_empty() {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.overlap_circle(center, radius, q)
    });
    match hits {
        Some(hits) => write_prefix(out, hits.into_iter().map(overlap_to_ffi)),
        None => 0,
    }
}

/// Find all entities whose colliders overlap a (rotated) box.
///
/// # Safety
///
/// Unless `buf_len` is zero, `out_buf` must point to `buf_len` writable
/// `FfiEntity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_overlap_box(
    world_id: u32,
    center: FfiVec2,
    angle: f32,
    half_extents: FfiVec2,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec2_from_ffi_checked(center, "box center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if !angle.is_finite() {
        set_last_error("box angle must be finite");
        return 0;
    }
    let half_extents = match require_positive_vec2(half_extents, "box half extents") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if out.is_empty() {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.overlap_box(center, half_extents, angle, q)
    });
    match hits {
        Some(hits) => write_prefix(out, hits.into_iter().map(overlap_to_ffi)),
        None => 0,
    }
}

/// Find all entities whose colliders contain the given 2D point.
///
/// # Safety
///
/// Unless `buf_len` is zero, `out_buf` must point to `buf_len` writable
/// `FfiEntity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_point_inside(
    world_id: u32,
    point: FfiVec2,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let point = match vec2_from_ffi_checked(point, "point") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if out.is_empty() {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.point_inside(point, q)
    });
    match hits {
        Some(hits) => write_prefix(out, hits.into_iter().map(overlap_to_ffi)),
        None => 0,
    }
}
