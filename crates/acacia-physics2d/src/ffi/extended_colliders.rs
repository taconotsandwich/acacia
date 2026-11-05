//! The capsule, polygon and edge collider entry points. The circle and box
//! variants, the collider discriminant and `ColliderProps2D` live in
//! [`super::colliders`].

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec2;

use crate::components::Collider2D;

use super::types::{
    COLLIDER_2D_CAPSULE_KEY, COLLIDER_2D_EDGE_KEY, COLLIDER_2D_POLYGON_KEY,
    COLLIDER_2D_TYPE_CAPSULE, COLLIDER_2D_TYPE_EDGE, COLLIDER_2D_TYPE_POLYGON,
    FfiCapsuleCollider2D, decode_vec2_list, defer_collider_2d_kind, encode_vec2_list,
    pending_collider_2d_kind,
};

/// Read the entity's `Collider2D::Capsule` data into `out`. The capsule axis
/// is local Y. Returns `ComponentNotFound` if the collider is not a Capsule.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCapsuleCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_capsule_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiCapsuleCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_CAPSULE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CAPSULE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Capsule");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Capsule {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCapsuleCollider2D {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Capsule");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Capsule`. The capsule axis is local Y.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCapsuleCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_capsule_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiCapsuleCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_CAPSULE);
            script_commands::overlay_record_value(e, COLLIDER_2D_CAPSULE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider2D::Capsule {
                            half_height: ffi.half_height,
                            radius: ffi.radius,
                        },
                    );
                }
            });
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(
            e,
            Collider2D::Capsule {
                half_height: ffi.half_height,
                radius: ffi.radius,
            },
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Replace the entity's `Collider2D` with `Polygon`. Vertices are read as
/// contiguous `(x, y)` `f32` pairs from `vertices_ptr` (`vertex_count` pairs).
/// Simple convex and concave outlines are accepted in either winding. The
/// rapier layer skips self-intersecting or degenerate outlines with a warning.
///
/// # Safety
///
/// `vertices_ptr` must point to `vertex_count * 2` readable `f32` values.
/// Must not be null when `vertex_count > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_polygon_collider_2d_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
) -> StatusCode {
    if vertex_count < 0 {
        set_last_error("negative vertex_count");
        return StatusCode::InvalidArgument;
    }
    if vertex_count > 0 && vertices_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let vcount = vertex_count as usize;
    let vertices: Vec<Vec2> = if vcount == 0 {
        Vec::new()
    } else {
        let raw = unsafe { std::slice::from_raw_parts(vertices_ptr, vcount * 2) };
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|c| Vec2::new(c[0], c[1]))
            .collect()
    };
    if script_commands::is_deferred() {
        let encoded = encode_vec2_list(&vertices);
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_POLYGON);
            script_commands::overlay_record_bytes(e, COLLIDER_2D_POLYGON_KEY, encoded);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider2D::Polygon { vertices });
                }
            });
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Collider2D::Polygon { vertices });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the number of vertices on the entity's polygon collider to
/// `out_count`. If the collider is not a polygon, writes 0.
///
/// # Safety
///
/// `out_count` must point to a valid, writable `i32`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_polygon_collider_2d_get_vertex_count(
    entity: FfiEntity,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_POLYGON {
                let count = script_commands::overlay_get_bytes(e, COLLIDER_2D_POLYGON_KEY)
                    .map(|bytes| bytes.len() / (2 * std::mem::size_of::<f32>()))
                    .unwrap_or(0);
                unsafe { *out_count = count as i32 };
                return StatusCode::Ok;
            }
            unsafe { *out_count = 0 };
            set_last_error("collider is not a Polygon");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Polygon { vertices }) => {
                unsafe { *out_count = vertices.len() as i32 };
                StatusCode::Ok
            }
            Some(_) => {
                unsafe { *out_count = 0 };
                set_last_error("collider is not a Polygon");
                StatusCode::ComponentNotFound
            }
            None => {
                unsafe { *out_count = 0 };
                set_last_error("entity has no Collider2D");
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

/// Copy up to `max_vertex_count` `(x, y)` pairs from the entity's polygon
/// collider into `out_buf` and return the number of vertices written. Returns
/// 0 if the collider is not a polygon or the entity is invalid.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `max_vertex_count * 2`
/// `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_polygon_collider_2d_get_vertices(
    entity: FfiEntity,
    out_buf: *mut f32,
    max_vertex_count: i32,
) -> i32 {
    if out_buf.is_null() || max_vertex_count <= 0 {
        return 0;
    }
    let cap = max_vertex_count as usize;
    let written = with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            return 0_usize;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind != COLLIDER_2D_TYPE_POLYGON {
                return 0_usize;
            }
            let Some(bytes) = script_commands::overlay_get_bytes(e, COLLIDER_2D_POLYGON_KEY) else {
                return 0_usize;
            };
            let vertices = decode_vec2_list(&bytes);
            let count = vertices.len().min(cap);
            for (i, v) in vertices.iter().take(count).enumerate() {
                unsafe {
                    *out_buf.add(i * 2) = v.x;
                    *out_buf.add(i * 2 + 1) = v.y;
                }
            }
            return count;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Polygon { vertices }) => {
                let count = vertices.len().min(cap);
                for (i, v) in vertices.iter().take(count).enumerate() {
                    unsafe {
                        *out_buf.add(i * 2) = v.x;
                        *out_buf.add(i * 2 + 1) = v.y;
                    }
                }
                count
            }
            _ => 0,
        }
    });
    written.unwrap_or(0) as i32
}

/// Replace the entity's `Collider2D` with an `Edge` polyline. Points are read
/// as contiguous `(x, y)` `f32` pairs from `points_ptr` (`point_count` pairs),
/// one segment between each consecutive pair. Returns `InvalidArgument` unless
/// there are at least two points and every coordinate is finite.
///
/// # Safety
///
/// `points_ptr` must point to `point_count * 2` readable `f32` values.
/// Must not be null when `point_count > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_edge_collider_2d_set_points(
    entity: FfiEntity,
    points_ptr: *const f32,
    point_count: i32,
) -> StatusCode {
    if point_count < 0 {
        set_last_error("negative point_count");
        return StatusCode::InvalidArgument;
    }
    if point_count > 0 && points_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let pcount = point_count as usize;
    let points: Vec<Vec2> = if pcount == 0 {
        Vec::new()
    } else {
        let raw = unsafe { std::slice::from_raw_parts(points_ptr, pcount * 2) };
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|c| Vec2::new(c[0], c[1]))
            .collect()
    };
    if !Collider2D::is_valid_edge(&points) {
        set_last_error("edge collider needs at least two finite points");
        return StatusCode::InvalidArgument;
    }
    if script_commands::is_deferred() {
        let encoded = encode_vec2_list(&points);
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_EDGE);
            script_commands::overlay_record_bytes(e, COLLIDER_2D_EDGE_KEY, encoded);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider2D::Edge { points });
                }
            });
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Collider2D::Edge { points });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the number of points on the entity's edge collider to `out_count`.
/// If the collider is not an edge, writes 0.
///
/// # Safety
///
/// `out_count` must point to a valid, writable `i32`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_edge_collider_2d_get_point_count(
    entity: FfiEntity,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_EDGE {
                let count = script_commands::overlay_get_bytes(e, COLLIDER_2D_EDGE_KEY)
                    .map(|bytes| bytes.len() / (2 * std::mem::size_of::<f32>()))
                    .unwrap_or(0);
                unsafe { *out_count = count as i32 };
                return StatusCode::Ok;
            }
            unsafe { *out_count = 0 };
            set_last_error("collider is not an Edge");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Edge { points }) => {
                unsafe { *out_count = points.len() as i32 };
                StatusCode::Ok
            }
            Some(_) => {
                unsafe { *out_count = 0 };
                set_last_error("collider is not an Edge");
                StatusCode::ComponentNotFound
            }
            None => {
                unsafe { *out_count = 0 };
                set_last_error("entity has no Collider2D");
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

/// Copy up to `max_point_count` `(x, y)` pairs from the entity's edge collider
/// into `out_buf` and return the number of points written. Returns 0 if the
/// collider is not an edge or the entity is invalid.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `max_point_count * 2`
/// `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_edge_collider_2d_get_points(
    entity: FfiEntity,
    out_buf: *mut f32,
    max_point_count: i32,
) -> i32 {
    if out_buf.is_null() || max_point_count <= 0 {
        return 0;
    }
    let cap = max_point_count as usize;
    let written = with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            return 0_usize;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind != COLLIDER_2D_TYPE_EDGE {
                return 0_usize;
            }
            let Some(bytes) = script_commands::overlay_get_bytes(e, COLLIDER_2D_EDGE_KEY) else {
                return 0_usize;
            };
            let points = decode_vec2_list(&bytes);
            let count = points.len().min(cap);
            for (i, v) in points.iter().take(count).enumerate() {
                unsafe {
                    *out_buf.add(i * 2) = v.x;
                    *out_buf.add(i * 2 + 1) = v.y;
                }
            }
            return count;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Edge { points }) => {
                let count = points.len().min(cap);
                for (i, v) in points.iter().take(count).enumerate() {
                    unsafe {
                        *out_buf.add(i * 2) = v.x;
                        *out_buf.add(i * 2 + 1) = v.y;
                    }
                }
                count
            }
            _ => 0,
        }
    });
    written.unwrap_or(0) as i32
}
