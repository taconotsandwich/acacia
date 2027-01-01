use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{Out, copy_truncating, query_out_slice};
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, TRUNCATED};
use acacia_navigation3d::TileCoord;
use acacia_navigation3d::bake::{BakeError3D, NavMeshBakeSettings3D, TiledBakeOutput};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

// =========================================================================
// Tile-aware bake FFI (wrap-and-split, iterator-handle pattern).
// =========================================================================

/// Flat bake-settings struct mirroring [`NavMeshBakeSettings3D`] minus the
/// optional bounds field (callers wanting custom bounds can bake on the
/// Rust side; this FFI uses auto-bounds for simplicity). All fields map
/// 1-to-1 onto the Rust struct so scripts can author settings with the
/// same defaults.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshBakeSettings3D {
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

impl TryFrom<FfiNavMeshBakeSettings3D> for NavMeshBakeSettings3D {
    type Error = BakeError3D;

    fn try_from(value: FfiNavMeshBakeSettings3D) -> Result<Self, BakeError3D> {
        Ok(Self::default()
            .with_cell_size(value.cell_size)?
            .with_cell_height(value.cell_height)?
            .with_min_region_area(value.min_region_area)
            .with_merge_region_area(value.merge_region_area)
            .with_max_edge_length(value.max_edge_length)?
            .with_max_simplification_error(value.max_simplification_error)?
            .with_max_verts_per_poly(value.max_verts_per_poly)?
            .with_detail_sample_distance(value.detail_sample_distance)?
            .with_detail_sample_max_error(value.detail_sample_max_error)?
            .with_two_sided_surfaces(value.two_sided_surfaces != 0))
    }
}

/// The bake settings a script passed, or nothing with the reason in the last
/// error.
pub(crate) fn bake_settings(value: FfiNavMeshBakeSettings3D) -> Option<NavMeshBakeSettings3D> {
    value
        .try_into()
        .map_err(|error: BakeError3D| set_last_error(&error.to_string()))
        .ok()
}

static BAKE_TILED_REGISTRY: SyncHandleTable<Vec<(TileCoord, Vec<u8>)>> = SyncHandleTable::new();

fn insert_bake_tiled_output(output: TiledBakeOutput) -> u64 {
    let mut tiles: Vec<(TileCoord, Vec<u8>)> = output.tiles.into_iter().collect();
    // Stable iteration order: ascending by (x, z) so script callers see
    // deterministic indices regardless of the underlying HashMap.
    tiles.sort_by_key(|a| (a.0.x, a.0.z));
    BAKE_TILED_REGISTRY.insert(tiles).unwrap_or(0)
}

/// Sibling of [`insert_bake_tiled_output`] reachable from
/// [`crate::navigation_builder`].
pub(crate) fn insert_bake_tiled_output_for_builder(output: TiledBakeOutput) -> u64 {
    insert_bake_tiled_output(output)
}

/// Number of tiles produced by `handle`. Returns -1 when the handle is
/// invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_tiled_count(handle: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return -1;
        }
        BAKE_TILED_REGISTRY
            .with_mut(handle, |tiles| tiles.len() as i32)
            .unwrap_or(-1)
    })
}

/// Fetch the tile coordinate and required byte-buffer length for the tile
/// at iterator slot `index`. Returns `true` on success; `false` when the
/// handle is invalid or `index` is out of range. Each out may be null, which
/// skips that value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_tiled_get_tile(
    handle: u64,
    index: u32,
    out_x: Out<'_, i32>,
    out_z: Out<'_, i32>,
    out_byte_len: Out<'_, u32>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        BAKE_TILED_REGISTRY
            .with_mut(handle, |tiles| {
                let Some(slot) = tiles.get(index as usize) else {
                    return false;
                };
                out_x.write(slot.0.x);
                out_z.write(slot.0.z);
                out_byte_len.write(slot.1.len() as u32);
                true
            })
            .unwrap_or(false)
    })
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
pub unsafe extern "C" fn acacia_nav3d_bake_tiled_copy_bytes(
    handle: u64,
    index: u32,
    out_buf: *mut u8,
    buf_cap: u32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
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
        BAKE_TILED_REGISTRY
            .with_mut(handle, |tiles| {
                let Some(slot) = tiles.get(index as usize) else {
                    return ERROR_INVALID_ARG;
                };
                if slot.1.len() > buf_cap as usize {
                    return TRUNCATED;
                }
                copy_truncating(out_buf, &slot.1).required as i32
            })
            .unwrap_or(ERROR_INVALID_ARG)
    })
}

/// Release the iterator slab entry identified by `handle`. Returns `true`
/// when an entry was removed; `false` for handle 0 / unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_tiled_destroy(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return false;
        }
        BAKE_TILED_REGISTRY.remove(handle).is_some()
    })
}
