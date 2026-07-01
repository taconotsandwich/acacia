use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation::bake::{BakeSurface, NavMeshBakeSettings, NavMeshBuilder, TiledBakeOutput};
use acacia_navigation::{AgentType, TileCoord};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::FfiVec3;
use glam::Vec3;

use super::{ERROR_INVALID_ARG, TRUNCATED};

// =========================================================================
// Tile-aware bake FFI (wrap-and-split, iterator-handle pattern).
// =========================================================================

/// Flat bake-settings struct mirroring [`NavMeshBakeSettings`] minus the
/// optional bounds field (callers wanting custom bounds can bake on the
/// Rust side; this FFI uses auto-bounds for simplicity). All fields map
/// 1-to-1 onto the Rust struct so scripts can author settings with the
/// same defaults.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshBakeSettings {
    pub cell_size: f32,
    pub cell_height: f32,
    pub min_region_area: u32,
    pub merge_region_area: u32,
    pub max_edge_length: f32,
    pub max_simplification_error: f32,
    pub max_verts_per_poly: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub detail_sample_distance: f32,
    pub detail_sample_max_error: f32,
    pub two_sided_surfaces: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
}

impl From<FfiNavMeshBakeSettings> for NavMeshBakeSettings {
    fn from(value: FfiNavMeshBakeSettings) -> Self {
        Self {
            cell_size: value.cell_size,
            cell_height: value.cell_height,
            min_region_area: value.min_region_area,
            merge_region_area: value.merge_region_area,
            max_edge_length: value.max_edge_length,
            max_simplification_error: value.max_simplification_error,
            max_verts_per_poly: value.max_verts_per_poly,
            detail_sample_distance: value.detail_sample_distance,
            detail_sample_max_error: value.detail_sample_max_error,
            bounds: None,
            two_sided_surfaces: value.two_sided_surfaces != 0,
        }
    }
}

/// Process-global slab keyed by `u64` iterator handle, each entry holding
/// the per-tile ATIL bytes produced by a [`NavMeshBuilder::bake_tiled`]
/// call. Entries are explicitly destroyed via
/// [`acacia_nav_bake_tiled_destroy`]; failure to destroy leaks the slab
/// entry until the process exits.
struct BakeTiledEntry {
    /// Sorted tile list for stable iteration order across calls. The slot
    /// index in this vector is the `index` parameter exposed via the FFI
    /// `get_tile` / `copy_bytes` exports.
    tiles: Vec<(TileCoord, Vec<u8>)>,
}

struct BakeTiledRegistry {
    next_id: u64,
    entries: HashMap<u64, BakeTiledEntry>,
}

impl BakeTiledRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn bake_tiled_registry() -> &'static Mutex<BakeTiledRegistry> {
    static REGISTRY: OnceLock<Mutex<BakeTiledRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BakeTiledRegistry::new()))
}

fn lock_bake_tiled_registry() -> std::sync::MutexGuard<'static, BakeTiledRegistry> {
    match bake_tiled_registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

fn insert_bake_tiled_output(output: TiledBakeOutput) -> u64 {
    let mut tiles: Vec<(TileCoord, Vec<u8>)> = output.tiles.into_iter().collect();
    // Stable iteration order: ascending by (x, z) so script callers see
    // deterministic indices regardless of the underlying HashMap.
    tiles.sort_by(|a, b| (a.0.x, a.0.z).cmp(&(b.0.x, b.0.z)));
    let mut reg = lock_bake_tiled_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, BakeTiledEntry { tiles });
    id
}

/// Sibling of [`insert_bake_tiled_output`] reachable from
/// [`crate::ffi::navigation_builder`]. The two callers funnel through the
/// same registry so the existing `_count` / `_get_tile` / `_copy_bytes` /
/// `_destroy` exports work uniformly regardless of whether the iterator
/// handle came from the flat bake export or the builder bake export.
pub(crate) fn insert_bake_tiled_output_for_builder(output: TiledBakeOutput) -> u64 {
    insert_bake_tiled_output(output)
}

/// Bake a tile-aware navmesh from caller-supplied surface geometry. Returns
/// a non-zero iterator handle on success; 0 on error (last-error is set).
///
/// The bake uses the default `AgentType` with id `agent_type_id` overridden,
/// matching the existing `acacia_nav_*` convention that callers identify
/// agent types by id rather than authoring full type records.
///
/// # Deprecated path
///
/// This flat export accepts only a single surface and no obstacle /
/// area-modifier / off-mesh-link input. New callers should stage their
/// bake input via [`crate::ffi::navigation_builder::acacia_nav_builder_create`]
/// and friends, then drive the bake through
/// [`crate::ffi::navigation_builder::acacia_nav_builder_bake_tiled`]. This
/// flat export is retained for backward compatibility with existing C#
/// callers and will continue to work for simple single-surface bakes.
///
/// # Safety
///
/// `vertices` must point to `vertex_count` valid `FfiVec3` elements (or be
/// null when `vertex_count == 0`). `indices` must point to `index_count`
/// valid `u32` elements (or be null when `index_count == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled(
    vertices: *const FfiVec3,
    vertex_count: u32,
    indices: *const u32,
    index_count: u32,
    settings: FfiNavMeshBakeSettings,
    tile_size: f32,
    agent_type_id: u32,
) -> u64 {
    if vertex_count == 0 || index_count == 0 {
        set_last_error("bake_tiled requires at least one surface triangle");
        return 0;
    }
    if vertices.is_null() || indices.is_null() {
        set_last_error("bake_tiled vertex/index pointer is null");
        return 0;
    }
    if !tile_size.is_finite() || tile_size <= 0.0 {
        set_last_error("bake_tiled tile_size must be positive and finite");
        return 0;
    }

    // SAFETY: caller asserts pointer validity for the declared lengths.
    let raw_verts: &[FfiVec3] =
        unsafe { std::slice::from_raw_parts(vertices, vertex_count as usize) };
    let raw_indices: &[u32] = unsafe { std::slice::from_raw_parts(indices, index_count as usize) };
    let verts: Vec<Vec3> = raw_verts.iter().map(|v| Vec3::new(v.x, v.y, v.z)).collect();

    let surface = BakeSurface {
        vertices: verts,
        indices: raw_indices.to_vec(),
        area_override: None,
    };
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(surface);

    let mut agent = AgentType::default();
    agent.id = agent_type_id;
    let bake_settings: NavMeshBakeSettings = settings.into();

    let output = match builder.bake_tiled(tile_size, &agent, &bake_settings) {
        Ok(o) => o,
        Err(err) => {
            set_last_error(&format!("bake_tiled failed: {err}"));
            return 0;
        }
    };

    insert_bake_tiled_output(output)
}

/// Number of tiles produced by `handle`. Returns -1 when the handle is
/// invalid.
#[no_mangle]
pub extern "C" fn acacia_nav_bake_tiled_count(handle: u64) -> i32 {
    if handle == 0 {
        return -1;
    }
    let reg = lock_bake_tiled_registry();
    match reg.entries.get(&handle) {
        Some(entry) => entry.tiles.len() as i32,
        None => -1,
    }
}

/// Fetch the tile coordinate and required byte-buffer length for the tile
/// at iterator slot `index`. Returns `true` on success; `false` when the
/// handle is invalid or `index` is out of range.
///
/// # Safety
///
/// Each out-pointer may be null (skipped) or point to a writable slot of
/// the declared size.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled_get_tile(
    handle: u64,
    index: u32,
    out_x: *mut i32,
    out_z: *mut i32,
    out_byte_len: *mut u32,
) -> bool {
    if handle == 0 {
        return false;
    }
    let reg = lock_bake_tiled_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return false,
    };
    let slot = match entry.tiles.get(index as usize) {
        Some(s) => s,
        None => return false,
    };
    if !out_x.is_null() {
        // SAFETY: caller asserts writability.
        unsafe { *out_x = slot.0.x };
    }
    if !out_z.is_null() {
        unsafe { *out_z = slot.0.z };
    }
    if !out_byte_len.is_null() {
        unsafe { *out_byte_len = slot.1.len() as u32 };
    }
    true
}

/// Copy the ATIL bytes for the tile at iterator slot `index` into the
/// caller buffer. Returns the number of bytes written, or `-1` when the
/// buffer is too small. Returns `-2` (ERROR_INVALID_ARG) for invalid
/// handle / out-of-range index.
///
/// # Safety
///
/// `out_buf` must point to `buf_cap` writable bytes (or be null when
/// `buf_cap == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled_copy_bytes(
    handle: u64,
    index: u32,
    out_buf: *mut u8,
    buf_cap: u32,
) -> i32 {
    if handle == 0 {
        return ERROR_INVALID_ARG;
    }
    let reg = lock_bake_tiled_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return ERROR_INVALID_ARG,
    };
    let slot = match entry.tiles.get(index as usize) {
        Some(s) => s,
        None => return ERROR_INVALID_ARG,
    };
    let bytes = &slot.1;
    let total = bytes.len();
    if total > buf_cap as usize {
        return TRUNCATED;
    }
    if !out_buf.is_null() && total > 0 {
        // SAFETY: caller asserts the buffer is at least `buf_cap` bytes,
        // and `total <= buf_cap` per the check above.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, total);
        }
    }
    total as i32
}

/// Release the iterator slab entry identified by `handle`. Returns `true`
/// when an entry was removed; `false` for handle 0 / unknown ids.
#[no_mangle]
pub extern "C" fn acacia_nav_bake_tiled_destroy(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_bake_tiled_registry();
    reg.entries.remove(&handle).is_some()
}
