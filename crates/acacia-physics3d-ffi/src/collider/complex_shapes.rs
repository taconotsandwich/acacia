use acacia_physics3d::Collider3D;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::helpers::defer_collider_kind;
use super::types::{COLLIDER_TYPE_HEIGHTFIELD, COLLIDER_TYPE_MESH};

/// Replace the entity's `Collider3D` with `Collider3D::Mesh`.
///
/// # Safety
///
/// `vertices_ptr` must point to `vertex_count * 3` readable `f32` values (3
/// floats per vertex), and `indices_ptr` to `triangle_count * 3` readable `u32`
/// values (3 indices per triangle).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_collider_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
    indices_ptr: *const u32,
    triangle_count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // C# passes null for an empty array, so an empty mesh is refused here
        // rather than as a null pointer.
        if vertex_count == 0 || triangle_count == 0 {
            set_last_error("trimesh needs at least one vertex and one triangle");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: C# passes `vertices_ptr` as `vertex_count` vertices of three f32
        // each, which is the layout of `[f32; 3]`; `slice` checks the byte size.
        let raw_vertices = match unsafe { slice(vertices_ptr.cast::<[f32; 3]>(), vertex_count) } {
            Ok(raw_vertices) => raw_vertices,
            Err(err) => return report("vertices_ptr", err),
        };
        // SAFETY: C# passes `indices_ptr` as `triangle_count` triangles of three
        // u32 each, which is the layout of `[u32; 3]`; `slice` checks the byte size.
        let raw_indices = match unsafe { slice(indices_ptr.cast::<[u32; 3]>(), triangle_count) } {
            Ok(raw_indices) => raw_indices,
            Err(err) => return report("indices_ptr", err),
        };
        let vertices: Vec<glam::Vec3> = raw_vertices
            .iter()
            .map(|&vertex| glam::Vec3::from_array(vertex))
            .collect();
        let indices: Vec<[u32; 3]> = raw_indices.to_vec();

        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_MESH);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(e, Collider3D::Mesh { vertices, indices });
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
            let collider = Collider3D::Mesh { vertices, indices };
            world.add_component(e, collider);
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

/// Replace the entity's `Collider3D` with `Collider3D::Heightfield`.
///
/// # Safety
///
/// `heights_ptr` must point to `rows * cols` readable `f32` values in row-major
/// order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
    acacia_scripting_core::abi::guard(|| {
        if rows < 0 || cols < 0 {
            set_last_error("negative dimension");
            return StatusCode::InvalidArgument;
        }
        // C# passes null for an empty array, so an empty heightfield is refused
        // here rather than as a null pointer.
        if rows == 0 || cols == 0 {
            set_last_error("heightfield needs at least one row and one column");
            return StatusCode::InvalidArgument;
        }

        // The product of two non-negative i32 values always fits in i64; `slice`
        // then checks that it fits in usize and in `isize::MAX` bytes.
        let total = i64::from(rows) * i64::from(cols);
        // SAFETY: C# passes `heights_ptr` as `rows * cols` row-major f32 heights.
        let raw = match unsafe { slice(heights_ptr, total) } {
            Ok(raw) => raw,
            Err(err) => return report("heights_ptr", err),
        };
        // `cols` is positive here, so the row width is at least one.
        let heights: Vec<Vec<f32>> = raw.chunks_exact(cols as usize).map(|row| row.to_vec()).collect();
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
    })
}
