use acacia_core::engine::ToGlam;
use acacia_navigation::area::NavAreaId;
use std::ffi::c_void;

use acacia_core::{Quaternion, Vector3};
use acacia_ffi_abi::{slice, utf8};
use acacia_navigation::area::MAX_AREAS;
use acacia_navigation3d::bake::{BakeAreaModifier, BakeObstacle, BakeProgress, BakeSurface};
use acacia_navigation3d::off_mesh_link::OffMeshLink;
use acacia_navigation3d::{AreaModifierShape, ObstacleShape3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiQuat, FfiVec3, report};

use super::registry;

const OBSTACLE_SHAPE_BOX: u8 = 0;
const OBSTACLE_SHAPE_CYLINDER: u8 = 1;
const AREA_MODIFIER_SHAPE_BOX: u8 = 0;
const AREA_MODIFIER_SHAPE_SPHERE: u8 = 1;

fn vec3_from_ffi(v: FfiVec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

fn quat_from_ffi(q: FfiQuat) -> Option<Quaternion> {
    let quat = Quaternion::new(q.x, q.y, q.z, q.w);
    if !quat.is_finite() || quat.length_squared() <= 0.0 {
        return None;
    }
    Some(quat.normalize())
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
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        if vertex_count == 0 || index_count == 0 {
            set_last_error("add_surface requires non-empty vertices and indices");
            return false;
        }
        if area_id != u8::MAX && usize::from(area_id) >= MAX_AREAS {
            set_last_error("add_surface area_id must be below 64 or 255");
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
        let verts: Vec<Vector3> = raw_verts.iter().map(|v| Vector3::new(v.x, v.y, v.z)).collect();

        registry::with_builder_mut(handle, |entry| {
            entry.add_surface(BakeSurface {
                vertices: verts,
                indices: raw_indices.to_vec(),
                // `u8::MAX` is the FFI sentinel for "no override"; any other value
                // becomes the per-surface area override.
                area_override: if area_id == u8::MAX {
                    None
                } else {
                    Some(NavAreaId(area_id))
                },
            });
        })
        .is_some()
    })
}

/// Append a bake-time obstacle to the builder.
/// `shape_kind == 0` uses `half_extents` as an oriented box; `shape_kind == 1`
/// uses `radius` and `height` as a cylinder.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_obstacle(
    handle: u64,
    shape_kind: u8,
    half_extents: FfiVec3,
    radius: f32,
    height: f32,
    position: FfiVec3,
    rotation: FfiQuat,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        let pos = vec3_from_ffi(position);
        if !pos.is_finite() {
            set_last_error("add_obstacle position must be finite");
            return false;
        }
        let Some(rot) = quat_from_ffi(rotation) else {
            set_last_error("add_obstacle rotation must be a finite non-zero quaternion");
            return false;
        };
        let shape = match shape_kind {
            OBSTACLE_SHAPE_BOX => {
                let half = vec3_from_ffi(half_extents);
                if !half.is_finite() || half.to_glam().min_element() <= 0.0 {
                    set_last_error("add_obstacle box half_extents must be positive and finite");
                    return false;
                }
                ObstacleShape3D::Box { half_extents: half }
            }
            OBSTACLE_SHAPE_CYLINDER => {
                if !radius.is_finite() || radius <= 0.0 || !height.is_finite() || height <= 0.0 {
                    set_last_error("add_obstacle cylinder requires positive finite radius and height");
                    return false;
                }
                ObstacleShape3D::Cylinder { radius, height }
            }
            _ => {
                set_last_error("add_obstacle shape_kind must be 0 (box) or 1 (cylinder)");
                return false;
            }
        };
        registry::with_builder_mut(handle, |entry| {
            entry.add_obstacle(BakeObstacle {
                shape,
                transform: (pos, rot),
            });
        })
        .is_some()
    })
}

/// Append a bake-time area modifier volume to the builder.
/// `shape_kind == 0` uses `half_extents` as an oriented box; `shape_kind == 1`
/// uses `radius` as a sphere.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_add_area_modifier(
    handle: u64,
    area_id: u8,
    shape_kind: u8,
    half_extents: FfiVec3,
    radius: f32,
    transform_pos: FfiVec3,
    transform_rot: FfiQuat,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        if usize::from(area_id) >= MAX_AREAS {
            set_last_error("add_area_modifier area_id must be below 64");
            return false;
        }
        let pos = vec3_from_ffi(transform_pos);
        if !pos.is_finite() {
            set_last_error("add_area_modifier transform_pos must be finite");
            return false;
        }
        let Some(rot) = quat_from_ffi(transform_rot) else {
            set_last_error("add_area_modifier transform_rot must be a finite non-zero quaternion");
            return false;
        };
        let shape = match shape_kind {
            AREA_MODIFIER_SHAPE_BOX => {
                let half = vec3_from_ffi(half_extents);
                if !half.is_finite() || half.to_glam().min_element() <= 0.0 {
                    set_last_error("add_area_modifier box half_extents must be positive and finite");
                    return false;
                }
                AreaModifierShape::Box { half_extents: half }
            }
            AREA_MODIFIER_SHAPE_SPHERE => {
                if !radius.is_finite() || radius <= 0.0 {
                    set_last_error("add_area_modifier sphere radius must be positive and finite");
                    return false;
                }
                AreaModifierShape::Sphere { radius }
            }
            _ => {
                set_last_error("add_area_modifier shape_kind must be 0 (box) or 1 (sphere)");
                return false;
            }
        };
        registry::with_builder_mut(handle, |entry| {
            entry.add_area_modifier(BakeAreaModifier {
                area: NavAreaId(area_id),
                shape,
                transform_pos: pos,
                transform_rot: rot,
            });
        })
        .is_some()
    })
}

/// Append an off-mesh link to the builder.
///
/// # Safety
///
/// `tag_ptr` points to `tag_len` readable UTF-8 bytes, or `tag_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_builder_add_off_mesh_link(
    handle: u64,
    start: FfiVec3,
    end: FfiVec3,
    width: f32,
    bidirectional: FfiBool,
    area_id: u8,
    tag_ptr: *const u8,
    tag_len: u32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        let start = vec3_from_ffi(start);
        let end = vec3_from_ffi(end);
        if !(start.is_finite() && end.is_finite()) {
            set_last_error("add_off_mesh_link endpoints must be finite");
            return false;
        }
        if !width.is_finite() || width <= 0.0 {
            set_last_error("add_off_mesh_link width must be positive and finite");
            return false;
        }
        if usize::from(area_id) >= MAX_AREAS {
            set_last_error("add_off_mesh_link area_id must be below 64");
            return false;
        }
        let tag = if tag_len == 0 {
            String::new()
        } else {
            // SAFETY: C# passes `tag_ptr` as `tag_len` readable UTF-8 bytes.
            match unsafe { utf8(tag_ptr, tag_len) } {
                Ok(s) => s.to_string(),
                Err(err) => {
                    report("tag_ptr", err);
                    return false;
                }
            }
        };
        registry::with_builder_mut(handle, |entry| {
            entry.add_off_mesh_link(
                OffMeshLink::default()
                    .with_start(start)
                    .with_end(end)
                    .with_bidirectional(bool::from(bidirectional))
                    .with_area(NavAreaId(area_id))
                    .with_width(width)
                    .with_tag(tag),
            );
        })
        .is_some()
    })
}

type ProgressInvokeFn = unsafe extern "C" fn(*mut c_void, u8, f32);
type ProgressReleaseFn = unsafe extern "C" fn(*mut c_void);

struct ManagedProgressCallback {
    context: *mut c_void,
    invoke: ProgressInvokeFn,
    release: ProgressReleaseFn,
}

// SAFETY: `invoke` and `release` are static C-ABI function pointers and
// `context` is an owned managed GCHandle pointer freed once in `Drop`.
unsafe impl Send for ManagedProgressCallback {}
// SAFETY: `invoke` is invoked from at most one bake stage transition at a time
// per bake and uses only immutable context pointer state.
unsafe impl Sync for ManagedProgressCallback {}

impl ManagedProgressCallback {
    fn call(&self, progress: BakeProgress) {
        // SAFETY: `self` keeps `context` alive until `Drop` invokes `release`.
        unsafe { (self.invoke)(self.context, progress.stage as u8, progress.fraction) };
    }
}

impl Drop for ManagedProgressCallback {
    fn drop(&mut self) {
        // SAFETY: `release` frees `context` exactly once when the final `Arc`
        // clone of the progress callback drops.
        unsafe { (self.release)(self.context) };
    }
}

/// Install a native-to-managed progress callback on the builder.
///
/// On success, native takes ownership of `context` and invokes `release(context)`
/// exactly once when the callback is replaced or the final builder/async-bake
/// clone drops. On failure, ownership of `context` remains with the caller.
///
/// # Safety
///
/// `invoke` and `release` must be valid `extern "C"` function pointers that
/// never unwind. `context` must stay valid until `release(context)` is called.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_builder_set_progress_callback(
    handle: u64,
    invoke: Option<ProgressInvokeFn>,
    release: Option<ProgressReleaseFn>,
    context: *mut c_void,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            set_last_error("set_progress_callback requires a valid builder handle");
            return false;
        }
        let (Some(invoke), Some(release)) = (invoke, release) else {
            set_last_error("set_progress_callback requires non-null invoke and release callbacks");
            return false;
        };
        if context.is_null() {
            set_last_error("set_progress_callback requires a non-null context");
            return false;
        }
        let mut guard = Some(ManagedProgressCallback {
            context,
            invoke,
            release,
        });
        let installed = registry::with_builder_mut(handle, |entry| {
            let owned = guard.take().expect("guard present once");
            let builder = acacia_navigation3d::engine::builder_with_progress_callback(
                std::mem::take(entry),
                Box::new(move |progress: BakeProgress| {
                    owned.call(progress);
                }),
            );
            *entry = builder;
        })
        .is_some();
        if !installed {
            // Keep ownership with the caller on failure: do not run `Drop::drop`.
            std::mem::forget(guard);
            set_last_error("nav builder handle not found in registry");
        }
        installed
    })
}
