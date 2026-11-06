use crate::Collider3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::helpers::defer_collider_kind;
use super::types::{COLLIDER_TYPE_HEIGHTFIELD, COLLIDER_TYPE_TRIMESH};

/// Replace the entity's `Collider3D` with `Collider3D::TriMesh`.
///
/// # Safety
///
/// `vertices_ptr` must point to `vertex_count * 3` readable `f32` values (3 floats per vertex).
/// `indices_ptr` must point to `triangle_count * 3` readable `u32` values (3 indices per triangle).
/// Neither pointer may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_trimesh_collider_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
    indices_ptr: *const u32,
    triangle_count: i32,
) -> StatusCode {
    if vertices_ptr.is_null() || indices_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if vertex_count < 0 || triangle_count < 0 {
        set_last_error("negative count");
        return StatusCode::InvalidArgument;
    }

    let vcount = vertex_count as usize;
    let tcount = triangle_count as usize;

    let raw_floats = unsafe { std::slice::from_raw_parts(vertices_ptr, vcount * 3) };
    let vertices: Vec<glam::Vec3> = raw_floats
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| glam::Vec3::new(c[0], c[1], c[2]))
        .collect();

    let raw_indices = unsafe { std::slice::from_raw_parts(indices_ptr, tcount * 3) };
    let indices: Vec<[u32; 3]> = raw_indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_TRIMESH);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider3D::TriMesh { vertices, indices });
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
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let collider = Collider3D::TriMesh { vertices, indices };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Replace the entity's `Collider3D` with `Collider3D::Heightfield`.
///
/// # Safety
///
/// `heights_ptr` must point to `rows * cols` readable `f32` values in row-major order.
/// Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_heightfield_collider_set(
    entity: FfiEntity,
    heights_ptr: *const f32,
    rows: i32,
    cols: i32,
    scale_x: f32,
    scale_y: f32,
    scale_z: f32,
) -> StatusCode {
    if heights_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if rows < 0 || cols < 0 {
        set_last_error("negative dimension");
        return StatusCode::InvalidArgument;
    }

    let nrows = rows as usize;
    let ncols = cols as usize;
    let total = nrows * ncols;

    let raw = unsafe { std::slice::from_raw_parts(heights_ptr, total) };
    let heights: Vec<Vec<f32>> = raw.chunks_exact(ncols).map(|row| row.to_vec()).collect();
    let scale = glam::Vec3::new(scale_x, scale_y, scale_z);

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_HEIGHTFIELD);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider3D::Heightfield { heights, scale });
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
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let collider = Collider3D::Heightfield { heights, scale };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
