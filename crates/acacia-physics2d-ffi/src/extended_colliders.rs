//! The capsule, polygon and edge collider entry points. The circle and box
//! variants, the collider discriminant and `ColliderProps2D` live in
//! [`super::colliders`].

use acacia_core::Entity;
use acacia_physics2d::components::Collider2D;
use acacia_scripting_core::abi::{ArgError, In, Out, out_slice, required, slice, write_iter};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use crate::ffi_types::FfiCapsuleCollider2D;

use super::types::{
    COLLIDER_2D_CAPSULE_KEY, COLLIDER_2D_EDGE_KEY, COLLIDER_2D_POLYGON_KEY, COLLIDER_2D_TYPE_CAPSULE,
    COLLIDER_2D_TYPE_EDGE, COLLIDER_2D_TYPE_POLYGON, decode_vec2_list, defer_collider_2d_kind, encode_vec2_list,
    pending_collider_2d_kind,
};

/// Read the entity's `Collider2D::Capsule` data into `out`. The capsule axis
/// is local Y. Returns `ComponentNotFound` if the collider is not a Capsule.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_capsule_collider2d_get(entity: FfiEntity, out: Out<'_, FfiCapsuleCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_2d_kind(e) {
                if kind == COLLIDER_2D_TYPE_CAPSULE
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CAPSULE_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Capsule");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Capsule { half_height, radius }) => {
                    out.write(FfiCapsuleCollider2D {
                        half_height: *half_height,
                        radius: *radius,
                    });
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
    })
}

/// Replace the entity's `Collider2D` with `Capsule`. The capsule axis is local Y.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_capsule_collider2d_set(entity: FfiEntity, data: In<'_, FfiCapsuleCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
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
    })
}

/// Replace the entity's `Collider2D` with `Polygon`. Vertices are read as
/// contiguous `(x, y)` `f32` pairs from `vertices_ptr` (`vertex_count` pairs).
/// Simple convex and concave outlines are accepted in either winding. The
/// rapier layer skips self-intersecting or degenerate outlines with a warning.
///
/// # Safety
///
/// Unless `vertex_count` is zero, `vertices_ptr` must point to
/// `vertex_count * 2` readable `f32` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_polygon_collider_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `vertices_ptr` as `vertex_count` `(x, y)` pairs of f32,
        // which is the layout of `[f32; 2]`.
        let vertices = match unsafe { slice(vertices_ptr.cast::<[f32; 2]>(), vertex_count) } {
            Ok(pairs) => pairs.iter().copied().map(Vec2::from_array).collect::<Vec<_>>(),
            Err(err) => return report("vertices_ptr", err),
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
    })
}

/// Write the number of vertices on the entity's polygon collider to
/// `out_count`. If the collider is not a polygon, writes 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_polygon_collider_get_vertex_count(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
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
                    out_count.write(count as i32);
                    return StatusCode::Ok;
                }
                out_count.write(0);
                set_last_error("collider is not a Polygon");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Polygon { vertices }) => {
                    out_count.write(vertices.len() as i32);
                    StatusCode::Ok
                }
                Some(_) => {
                    out_count.write(0);
                    set_last_error("collider is not a Polygon");
                    StatusCode::ComponentNotFound
                }
                None => {
                    out_count.write(0);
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
    })
}

/// Copy up to `max_vertex_count` `(x, y)` pairs from the entity's polygon
/// collider into `out_buf` and return the number of vertices written. Returns
/// 0 if the collider is not a polygon or the entity is invalid.
///
/// # Safety
///
/// Unless `max_vertex_count` is zero, `out_buf` must point to
/// `max_vertex_count * 2` writable `f32` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_polygon_collider_get_vertices(
    entity: FfiEntity,
    out_buf: *mut f32,
    max_vertex_count: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `max_vertex_count` writable `(x, y)` pairs
        // of f32, which is the layout of `[f32; 2]`.
        let out = match unsafe { out_slice(out_buf.cast::<[f32; 2]>(), max_vertex_count) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }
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
                return write_iter(out, decode_vec2_list(&bytes).into_iter().map(|v| v.to_array()));
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Polygon { vertices }) => write_iter(out, vertices.iter().map(Vec2::to_array)),
                _ => 0,
            }
        });
        written.unwrap_or(0) as i32
    })
}

/// Replace the entity's `Collider2D` with an `Edge` polyline. Points are read
/// as contiguous `(x, y)` `f32` pairs from `points_ptr` (`point_count` pairs),
/// one segment between each consecutive pair. Returns `InvalidArgument` unless
/// there are at least two points and every coordinate is finite.
///
/// # Safety
///
/// Unless `point_count` is zero, `points_ptr` must point to
/// `point_count * 2` readable `f32` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_edge_collider_set_points(
    entity: FfiEntity,
    points_ptr: *const f32,
    point_count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `points_ptr` as `point_count` `(x, y)` pairs of f32,
        // which is the layout of `[f32; 2]`.
        let points = match unsafe { slice(points_ptr.cast::<[f32; 2]>(), point_count) } {
            Ok(pairs) => pairs.iter().copied().map(Vec2::from_array).collect::<Vec<_>>(),
            Err(err) => return report("points_ptr", err),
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
    })
}

/// Write the number of points on the entity's edge collider to `out_count`.
/// If the collider is not an edge, writes 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_edge_collider_get_point_count(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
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
                    out_count.write(count as i32);
                    return StatusCode::Ok;
                }
                out_count.write(0);
                set_last_error("collider is not an Edge");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Edge { points }) => {
                    out_count.write(points.len() as i32);
                    StatusCode::Ok
                }
                Some(_) => {
                    out_count.write(0);
                    set_last_error("collider is not an Edge");
                    StatusCode::ComponentNotFound
                }
                None => {
                    out_count.write(0);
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
    })
}

/// Copy up to `max_point_count` `(x, y)` pairs from the entity's edge collider
/// into `out_buf` and return the number of points written. Returns 0 if the
/// collider is not an edge or the entity is invalid.
///
/// # Safety
///
/// Unless `max_point_count` is zero, `out_buf` must point to
/// `max_point_count * 2` writable `f32` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_edge_collider_get_points(
    entity: FfiEntity,
    out_buf: *mut f32,
    max_point_count: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `max_point_count` writable `(x, y)` pairs
        // of f32, which is the layout of `[f32; 2]`.
        let out = match unsafe { out_slice(out_buf.cast::<[f32; 2]>(), max_point_count) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }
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
                return write_iter(out, decode_vec2_list(&bytes).into_iter().map(|v| v.to_array()));
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Edge { points }) => write_iter(out, points.iter().map(Vec2::to_array)),
                _ => 0,
            }
        });
        written.unwrap_or(0) as i32
    })
}
