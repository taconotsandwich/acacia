use acacia_navigation3d::AreaModifierShape;
use acacia_navigation3d::bake::{BakeAreaModifier, BakeSurface};
use acacia_navigation3d::off_mesh_link::OffMeshLink;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiVec3, report};
use glam::{Quat, Vec3};

use super::registry;

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Append a triangle surface (vertices + indices) to the builder. `area_id`
/// becomes the per-surface area override; pass 0xFF to keep the bake's
/// default (Walkable) area.
///
/// Returns `false` on invalid handle / null pointer / zero count
/// arguments.
///
/// # Safety
///
/// `vertices_ptr` points to `vertex_count` readable `FfiVec3` values, or
/// `vertex_count` is 0. `indices_ptr` points to `index_count` readable `u32`
/// values, or `index_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_builder_add_surface(
    handle: u64,
    vertices_ptr: *const FfiVec3,
    vertex_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
    area_id: u8,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return false;
        }
        if vertex_count == 0 || index_count == 0 {
            set_last_error("add_surface requires non-empty vertices and indices");
            return false;
        }
        // SAFETY: C# passes `vertices_ptr` as `vertex_count` readable vertices.
        let raw_verts = match unsafe { slice(vertices_ptr, vertex_count) } {
            Ok(verts) => verts,
            Err(err) => {
                report("vertices_ptr", err);
                return false;
            }
        };
        // SAFETY: C# passes `indices_ptr` as `index_count` readable indices.
        let raw_indices = match unsafe { slice(indices_ptr, index_count) } {
            Ok(indices) => indices,
            Err(err) => {
                report("indices_ptr", err);
                return false;
            }
        };
        let verts: Vec<Vec3> = raw_verts.iter().map(|v| Vec3::new(v.x, v.y, v.z)).collect();

        registry::with_builder_mut(handle, |entry| {
            entry.add_surface(BakeSurface {
                vertices: verts,
                indices: raw_indices.to_vec(),
                // `u8::MAX` is the FFI sentinel for "no override"; any other value
                // becomes the per-surface area override.
                area_override: if area_id == u8::MAX { None } else { Some(area_id) },
            });
        })
        .is_some()
    })
}

/// Append a box obstacle to the builder. `rotation_y` is a rotation around
/// the world Y axis (radians). Returns `false` on invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_obstacle_box(
    handle: u64,
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation_y: f32,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return false;
        }
        registry::with_builder_mut(handle, |entry| {
            entry.add_obstacle_box(vec3_from_ffi(center), vec3_from_ffi(half_extents), rotation_y);
        })
        .is_some()
    })
}

/// Append a cylinder obstacle to the builder.
/// The cylinder is vertically oriented and `base` is the world-space origin
/// of the cylinder's axis -- the carving pipeline interprets this as the
/// center for cylinders, matching [`ObstacleShape3D::Cylinder`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_obstacle_cylinder(
    handle: u64,
    base: FfiVec3,
    height: f32,
    radius: f32,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return false;
        }
        if !height.is_finite() || height <= 0.0 || !radius.is_finite() || radius <= 0.0 {
            set_last_error("add_obstacle_cylinder requires positive finite height and radius");
            return false;
        }
        registry::with_builder_mut(handle, |entry| {
            entry.add_obstacle_cylinder(vec3_from_ffi(base), height, radius);
        })
        .is_some()
    })
}

/// Append a box area modifier volume to the builder. `min` and `max` are
/// the world-space AABB corners of the modifier; the call computes the
/// equivalent center + half-extents internally so the C# side passes
/// intuitive bounds without juggling quaternions.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_area_modifier(handle: u64, min: FfiVec3, max: FfiVec3, area_id: u8) -> bool {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return false;
        }
        let mn = vec3_from_ffi(min);
        let mx = vec3_from_ffi(max);
        if !(mn.is_finite() && mx.is_finite()) {
            set_last_error("add_area_modifier bounds must be finite");
            return false;
        }
        let center = (mn + mx) * 0.5;
        let half = (mx - mn).abs() * 0.5;
        registry::with_builder_mut(handle, |entry| {
            entry.add_area_modifier(BakeAreaModifier {
                area: area_id,
                shape: AreaModifierShape::Box { half_extents: half },
                transform_pos: center,
                transform_rot: Quat::IDENTITY,
            });
        })
        .is_some()
    })
}

/// Append an off-mesh link to the builder. `area_id` is the link's traversal
/// area (use [`acacia_navigation::area::AREA_JUMP`] = 2 for the default
/// jump tag). The tag is left blank; callers needing tag metadata should
/// stamp it via a future tag-aware export.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_off_mesh_link(
    handle: u64,
    start: FfiVec3,
    end: FfiVec3,
    radius: f32,
    bidirectional: FfiBool,
    area_id: u8,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return false;
        }
        if !radius.is_finite() || radius <= 0.0 {
            set_last_error("add_off_mesh_link radius must be positive and finite");
            return false;
        }
        registry::with_builder_mut(handle, |entry| {
            entry.add_off_mesh_link(OffMeshLink {
                start: vec3_from_ffi(start),
                end: vec3_from_ffi(end),
                bidirectional: bool::from(bidirectional),
                area: area_id,
                // OffMeshLink's `width` is the agent-radius threshold for who can
                // use the link (per the field doc: "agents wider than this cannot
                // use it"). The FFI surface names it `radius` to match the C# API
                // expectations; the units agree (matching the default 0.5m for a
                // standard humanoid agent).
                width: radius,
                tag: String::new(),
            });
        })
        .is_some()
    })
}
