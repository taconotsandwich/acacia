//! FFI surface for [`acacia_navigation::bake::NavMeshBuilder`]. Lets C#
//! callers stage non-trivial bake input (multiple surfaces, obstacles, area
//! modifiers, off-mesh links) and then drive the existing
//! [`NavMeshBuilder::bake`] / [`NavMeshBuilder::bake_tiled`] pipelines.
//!
//! Builder instances are tracked in a process-global registry keyed by an
//! opaque non-zero `u64` handle, mirroring the
//! [`crate::ffi::navigation_tiled`] handle-registry convention. The
//! registry uses a [`Mutex`]; lookups are short-lived so contention is
//! negligible. Each entry owns the builder by value -- builders are cheap
//! enough that `Clone` is acceptable, but the C# side never sees the
//! interior so it always reaches through the handle.
//!
//! Errors fall through to [`set_last_error`] in the same shape as the rest
//! of the navigation FFI: the call returns a failure sentinel (false / 0)
//! and the C# wrapper surfaces the error via the engine's standard
//! last-error buffer.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation::bake::{
    BakeAreaModifier, BakeObstacle, BakeSurface, NavMeshBakeSettings, NavMeshBuilder,
    TiledBakeOutput,
};
use acacia_navigation::components::AreaModifierShape;
use acacia_navigation::obstacle::ObstacleShape;
use acacia_navigation::off_mesh_link::OffMeshLink;
use acacia_navigation::AgentType;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::FfiVec3;
use glam::{Quat, Vec3};

use crate::ffi::navigation::{insert_bake_tiled_output_for_builder, FfiNavMeshBakeSettings};

/// Process-global registry of active builders, keyed by non-zero `u64`
/// handle.
struct BuilderRegistry {
    next_id: u64,
    entries: HashMap<u64, NavMeshBuilder>,
}

impl BuilderRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn builder_registry() -> &'static Mutex<BuilderRegistry> {
    static REG: OnceLock<Mutex<BuilderRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(BuilderRegistry::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, BuilderRegistry> {
    match builder_registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Allocate a fresh empty [`NavMeshBuilder`] and return its non-zero handle.
/// Returns 0 only if the registry exhausts the u64 id space (effectively
/// never).
#[no_mangle]
pub extern "C" fn acacia_nav_builder_create() -> u64 {
    let mut reg = lock_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, NavMeshBuilder::new());
    id
}

/// Release the builder identified by `handle`. Returns `true` when an entry
/// was removed; `false` for handle 0 / unknown ids.
#[no_mangle]
pub extern "C" fn acacia_nav_builder_destroy(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_registry();
    reg.entries.remove(&handle).is_some()
}

/// Clear the builder's staged input (surfaces, obstacles, modifiers, links)
/// without destroying the handle. Returns `false` for invalid handles.
#[no_mangle]
pub extern "C" fn acacia_nav_builder_clear(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    // Reset by overwriting with a fresh builder; preserves the entry's
    // handle so caller code holding the id keeps working.
    *entry = NavMeshBuilder::new();
    true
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
/// `vertices_ptr` must point to `vertex_count` valid `FfiVec3` elements;
/// `indices_ptr` must point to `index_count` valid `u32` elements. Pointers
/// may be null when the matching count is zero, in which case the call
/// returns `false` (no surface added).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_builder_add_surface(
    handle: u64,
    vertices_ptr: *const FfiVec3,
    vertex_count: u32,
    indices_ptr: *const u32,
    index_count: u32,
    area_id: u8,
) -> bool {
    if handle == 0 {
        return false;
    }
    if vertex_count == 0 || index_count == 0 {
        set_last_error("add_surface requires non-empty vertices and indices");
        return false;
    }
    if vertices_ptr.is_null() || indices_ptr.is_null() {
        set_last_error("add_surface vertex / index pointer is null");
        return false;
    }
    // SAFETY: caller asserts pointer validity for the declared lengths.
    let raw_verts: &[FfiVec3] =
        unsafe { std::slice::from_raw_parts(vertices_ptr, vertex_count as usize) };
    let raw_indices: &[u32] =
        unsafe { std::slice::from_raw_parts(indices_ptr, index_count as usize) };
    let verts: Vec<Vec3> = raw_verts.iter().map(|v| Vec3::new(v.x, v.y, v.z)).collect();

    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    entry.add_surface(BakeSurface {
        vertices: verts,
        indices: raw_indices.to_vec(),
        // `u8::MAX` is the FFI sentinel for "no override"; any other value
        // becomes the per-surface area override.
        area_override: if area_id == u8::MAX {
            None
        } else {
            Some(area_id)
        },
    });
    true
}

/// Append a box obstacle to the builder. `rotation_y` is a rotation around
/// the world Y axis (radians). Returns `false` on invalid handle.
#[no_mangle]
pub extern "C" fn acacia_nav_builder_add_obstacle_box(
    handle: u64,
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation_y: f32,
) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    let rot = if rotation_y.is_finite() && rotation_y != 0.0 {
        Quat::from_axis_angle(Vec3::Y, rotation_y)
    } else {
        Quat::IDENTITY
    };
    entry.add_obstacle(BakeObstacle {
        shape: ObstacleShape::Box {
            half_extents: vec3_from_ffi(half_extents),
        },
        transform: (vec3_from_ffi(center), rot),
    });
    true
}

/// Append a cylinder obstacle ("capsule" in C# convention) to the builder.
/// The cylinder is vertically oriented and `base` is the world-space origin
/// of the cylinder's axis -- the carving pipeline interprets this as the
/// center for cylinders, matching [`ObstacleShape::Cylinder`].
#[no_mangle]
pub extern "C" fn acacia_nav_builder_add_obstacle_capsule(
    handle: u64,
    base: FfiVec3,
    height: f32,
    radius: f32,
) -> bool {
    if handle == 0 {
        return false;
    }
    if !(height.is_finite() && height > 0.0) || !(radius.is_finite() && radius > 0.0) {
        set_last_error("add_obstacle_capsule requires positive finite height and radius");
        return false;
    }
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    entry.add_obstacle(BakeObstacle {
        shape: ObstacleShape::Cylinder { radius, height },
        transform: (vec3_from_ffi(base), Quat::IDENTITY),
    });
    true
}

/// Append a box area modifier volume to the builder. `min` and `max` are
/// the world-space AABB corners of the modifier; the call computes the
/// equivalent center + half-extents internally so the C# side passes
/// intuitive bounds without juggling quaternions.
#[no_mangle]
pub extern "C" fn acacia_nav_builder_add_area_modifier(
    handle: u64,
    min: FfiVec3,
    max: FfiVec3,
    area_id: u8,
) -> bool {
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
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    entry.add_area_modifier(BakeAreaModifier {
        area: area_id,
        shape: AreaModifierShape::Box { half_extents: half },
        transform_pos: center,
        transform_rot: Quat::IDENTITY,
    });
    true
}

/// Append an off-mesh link to the builder. `area_id` is the link's traversal
/// area (use [`acacia_navigation::area::AREA_JUMP`] = 2 for the default
/// jump tag). The tag is left blank; callers needing tag metadata should
/// stamp it via a future tag-aware export.
#[no_mangle]
pub extern "C" fn acacia_nav_builder_add_off_mesh_link(
    handle: u64,
    start: FfiVec3,
    end: FfiVec3,
    radius: f32,
    bidirectional: bool,
    area_id: u8,
) -> bool {
    if handle == 0 {
        return false;
    }
    if !radius.is_finite() || radius <= 0.0 {
        set_last_error("add_off_mesh_link radius must be positive and finite");
        return false;
    }
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(b) => b,
        None => return false,
    };
    entry.add_off_mesh_link(OffMeshLink {
        start: vec3_from_ffi(start),
        end: vec3_from_ffi(end),
        bidirectional,
        area: area_id,
        // OffMeshLink's `width` is the agent-radius threshold for who can
        // use the link (per the field doc: "agents wider than this cannot
        // use it"). The FFI surface names it `radius` to match the C# API
        // expectations; the units agree (matching the default 0.5m for a
        // standard humanoid agent).
        width: radius,
        tag: String::new(),
    });
    true
}

/// Bake a tile-aware navmesh through the builder. Returns a non-zero
/// iterator handle (poll with the existing `acacia_nav_bake_tiled_count` /
/// `_get_tile` / `_copy_bytes` exports) on success; 0 on error
/// (last-error is set).
#[no_mangle]
pub extern "C" fn acacia_nav_builder_bake_tiled(
    handle: u64,
    settings: FfiNavMeshBakeSettings,
    tile_size: f32,
    agent_type_id: u32,
) -> u64 {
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
    let builder = {
        let reg = lock_registry();
        match reg.entries.get(&handle) {
            Some(b) => b.clone(),
            None => {
                set_last_error("nav builder handle not found in registry");
                return 0;
            }
        }
    };

    let mut agent = AgentType::default();
    agent.id = agent_type_id;
    let bake_settings: NavMeshBakeSettings = settings.into();
    let output: TiledBakeOutput = match builder.bake_tiled(tile_size, &agent, &bake_settings) {
        Ok(o) => o,
        Err(err) => {
            set_last_error(&format!("bake_tiled failed: {err}"));
            return 0;
        }
    };

    insert_bake_tiled_output_for_builder(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_returns_nonzero_handle() {
        let h = acacia_nav_builder_create();
        assert_ne!(h, 0);
        assert!(acacia_nav_builder_destroy(h));
    }

    #[test]
    fn destroy_invalid_handle_returns_false() {
        assert!(!acacia_nav_builder_destroy(0));
        assert!(!acacia_nav_builder_destroy(u64::MAX));
    }

    #[test]
    fn clear_invalid_handle_returns_false() {
        assert!(!acacia_nav_builder_clear(0));
        assert!(!acacia_nav_builder_clear(u64::MAX));
    }

    #[test]
    fn add_surface_rejects_zero_counts() {
        let h = acacia_nav_builder_create();
        unsafe {
            assert!(!acacia_nav_builder_add_surface(
                h,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
            ));
        }
        assert!(acacia_nav_builder_destroy(h));
    }

    #[test]
    fn add_surface_rejects_invalid_handle() {
        let verts = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 3];
        let indices = [0u32, 1, 2];
        unsafe {
            assert!(!acacia_nav_builder_add_surface(
                0,
                verts.as_ptr(),
                verts.len() as u32,
                indices.as_ptr(),
                indices.len() as u32,
                u8::MAX,
            ));
        }
    }

    #[test]
    fn add_obstacle_box_rejects_invalid_handle() {
        let center = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let half = FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
        assert!(!acacia_nav_builder_add_obstacle_box(0, center, half, 0.0));
    }

    #[test]
    fn add_obstacle_capsule_validates_dimensions() {
        let h = acacia_nav_builder_create();
        let base = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert!(!acacia_nav_builder_add_obstacle_capsule(h, base, 0.0, 1.0));
        assert!(!acacia_nav_builder_add_obstacle_capsule(h, base, 1.0, 0.0));
        assert!(!acacia_nav_builder_add_obstacle_capsule(
            h,
            base,
            f32::NAN,
            1.0
        ));
        assert!(acacia_nav_builder_add_obstacle_capsule(h, base, 1.0, 0.5));
        assert!(acacia_nav_builder_destroy(h));
    }

    #[test]
    fn add_area_modifier_rejects_non_finite_bounds() {
        let h = acacia_nav_builder_create();
        let mn = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mx = FfiVec3 {
            x: f32::NAN,
            y: 1.0,
            z: 1.0,
        };
        assert!(!acacia_nav_builder_add_area_modifier(h, mn, mx, 1));
        assert!(acacia_nav_builder_destroy(h));
    }

    #[test]
    fn add_off_mesh_link_rejects_invalid_radius() {
        let h = acacia_nav_builder_create();
        let start = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let end = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        assert!(!acacia_nav_builder_add_off_mesh_link(
            h, start, end, 0.0, false, 2
        ));
        assert!(!acacia_nav_builder_add_off_mesh_link(
            h,
            start,
            end,
            f32::NAN,
            false,
            2
        ));
        assert!(acacia_nav_builder_add_off_mesh_link(
            h, start, end, 0.5, true, 2
        ));
        assert!(acacia_nav_builder_destroy(h));
    }

    #[test]
    fn bake_tiled_rejects_invalid_handle() {
        assert_eq!(
            acacia_nav_builder_bake_tiled(0, default_settings(), 32.0, 0),
            0
        );
        assert_eq!(
            acacia_nav_builder_bake_tiled(u64::MAX, default_settings(), 32.0, 0),
            0
        );
    }

    #[test]
    fn bake_tiled_rejects_bad_tile_size() {
        let h = acacia_nav_builder_create();
        assert_eq!(
            acacia_nav_builder_bake_tiled(h, default_settings(), 0.0, 0),
            0
        );
        assert_eq!(
            acacia_nav_builder_bake_tiled(h, default_settings(), -1.0, 0),
            0
        );
        assert_eq!(
            acacia_nav_builder_bake_tiled(h, default_settings(), f32::NAN, 0),
            0
        );
        assert!(acacia_nav_builder_destroy(h));
    }

    /// End-to-end smoke: stage a 32x32m flat surface, bake at 16m tile size,
    /// expect a non-zero iterator handle with a positive tile count.
    #[test]
    fn bake_tiled_round_trip() {
        use crate::ffi::navigation::{acacia_nav_bake_tiled_count, acacia_nav_bake_tiled_destroy};
        let h = acacia_nav_builder_create();
        let verts = [
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            FfiVec3 {
                x: 32.0,
                y: 0.0,
                z: 0.0,
            },
            FfiVec3 {
                x: 32.0,
                y: 0.0,
                z: 32.0,
            },
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 32.0,
            },
        ];
        let indices: [u32; 6] = [0, 2, 1, 0, 3, 2];
        unsafe {
            assert!(acacia_nav_builder_add_surface(
                h,
                verts.as_ptr(),
                verts.len() as u32,
                indices.as_ptr(),
                indices.len() as u32,
                u8::MAX,
            ));
        }
        let iter_handle = acacia_nav_builder_bake_tiled(h, default_settings(), 16.0, 0);
        assert_ne!(iter_handle, 0);
        let count = acacia_nav_bake_tiled_count(iter_handle);
        assert!(count > 0, "expected positive tile count, got {count}");
        assert!(acacia_nav_bake_tiled_destroy(iter_handle));
        assert!(acacia_nav_builder_destroy(h));
    }

    fn default_settings() -> FfiNavMeshBakeSettings {
        FfiNavMeshBakeSettings {
            cell_size: 1.0,
            cell_height: 0.2,
            min_region_area: 4,
            merge_region_area: 8,
            max_edge_length: 12.0,
            max_simplification_error: 1.3,
            max_verts_per_poly: 6,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            detail_sample_distance: 6.0,
            detail_sample_max_error: 1.0,
            two_sided_surfaces: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
        }
    }
}
