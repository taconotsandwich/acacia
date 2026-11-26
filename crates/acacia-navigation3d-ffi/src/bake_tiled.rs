use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation_core::TileCoord;
use acacia_navigation_core::bake::{NavMeshBakeSettings, TiledBakeOutput3D};
use acacia_scripting_core::abi::{Out, copy_truncating, query_out_slice};
use acacia_scripting_core::report;

use acacia_navigation_core::ffi::{ERROR_INVALID_ARG, TRUNCATED};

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
/// the per-tile ATIL bytes produced by a [`NavMeshBuilder3D::bake_tiled`]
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

fn insert_bake_tiled_output(output: TiledBakeOutput3D) -> u64 {
    let mut tiles: Vec<(TileCoord, Vec<u8>)> = output.tiles.into_iter().collect();
    // Stable iteration order: ascending by (x, z) so script callers see
    // deterministic indices regardless of the underlying HashMap.
    tiles.sort_by_key(|a| (a.0.x, a.0.z));
    let mut reg = lock_bake_tiled_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, BakeTiledEntry { tiles });
    id
}

/// Sibling of [`insert_bake_tiled_output`] reachable from
/// [`crate::navigation_builder`]. The two callers funnel through the
/// same registry so the existing `_count` / `_get_tile` / `_copy_bytes` /
/// `_destroy` exports work uniformly regardless of whether the iterator
/// handle came from the flat bake export or the builder bake export.
pub(crate) fn insert_bake_tiled_output_for_builder(output: TiledBakeOutput3D) -> u64 {
    insert_bake_tiled_output(output)
}

/// Bake a tile-aware navmesh from caller-supplied surface geometry. Returns
/// a non-zero iterator handle on success; 0 on error (last-error is set).
///
/// The bake uses the default `AgentType` with id `agent_type_id` overridden,
/// matching the existing `acacia_nav_*` convention that callers identify
/// agent types by id rather than authoring full type records.
/// Number of tiles produced by `handle`. Returns -1 when the handle is
/// invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
/// handle is invalid or `index` is out of range. Each out may be null, which
/// skips that value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_bake_tiled_get_tile(
    handle: u64,
    index: u32,
    out_x: Out<'_, i32>,
    out_z: Out<'_, i32>,
    out_byte_len: Out<'_, u32>,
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
    out_x.write(slot.0.x);
    out_z.write(slot.0.z);
    out_byte_len.write(slot.1.len() as u32);
    true
}

/// Copy the ATIL bytes for the tile at iterator slot `index` into the
/// caller buffer. Returns the number of bytes written, or `-1` when the
/// buffer is too small. Returns `-2` (ERROR_INVALID_ARG) for invalid
/// handle / out-of-range index.
///
/// # Safety
///
/// `out_buf` points to `buf_cap` writable bytes, or is null to ask only for
/// the byte count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_bake_tiled_copy_bytes(
    handle: u64,
    index: u32,
    out_buf: *mut u8,
    buf_cap: u32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_cap` writable bytes, or null.
    let out_buf = match unsafe { query_out_slice(out_buf, buf_cap) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return ERROR_INVALID_ARG;
        }
    };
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
    if slot.1.len() > buf_cap as usize {
        return TRUNCATED;
    }
    copy_truncating(out_buf, &slot.1).required as i32
}

/// Release the iterator slab entry identified by `handle`. Returns `true`
/// when an entry was removed; `false` for handle 0 / unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_bake_tiled_destroy(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_bake_tiled_registry();
    reg.entries.remove(&handle).is_some()
}
