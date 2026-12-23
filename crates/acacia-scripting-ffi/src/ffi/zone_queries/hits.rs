//! The C ABI list of the zones a query hits, copied into a caller's span.

use acacia_ffi_abi::{Out, query_out_slice, write_iter};
use acacia_scripting_core::ffi::access::ffi_entity;
use acacia_scripting_core::{FfiZoneHit, StatusCode};
use acacia_zone::{ZoneError, ZoneHit};

#[cfg(feature = "dimension-2d")]
use super::QuerySlot2D;
#[cfg(feature = "dimension-3d")]
use super::QuerySlot3D;
use super::{invalid, require_handle, stale, with_query_host};

fn ffi_hit(hit: ZoneHit) -> FfiZoneHit {
    FfiZoneHit {
        source: ffi_entity(hit.source),
        profile_id: *hit.profile.id().value().as_bytes(),
        factor: hit.factor,
        priority: hit.priority,
        is_global: u8::from(hit.is_global),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
    }
}

/// Copy the first `capacity` of `hits` into `out_hits` and write how many
/// there are, so a caller with too small a buffer learns the size it needs.
///
/// # Safety
/// `out_hits` is null or writable for `capacity` hits.
unsafe fn write_hits(
    hits: impl ExactSizeIterator<Item = ZoneHit>,
    out_hits: *mut FfiZoneHit,
    capacity: u32,
    total: Out<'_, u32>,
) -> Result<(), ZoneError> {
    if total.is_null() {
        return Err(invalid("hit total output is null"));
    }
    let count = u32::try_from(hits.len()).map_err(|_| invalid("zone hit count overflow"))?;
    // SAFETY: the caller guarantees `out_hits` is null or writable for `capacity` hits.
    let out = unsafe { query_out_slice(out_hits, capacity) }.map_err(|err| invalid(err.to_string()))?;
    write_iter(out, hits.map(ffi_hit));
    total.write(count);
    Ok(())
}

#[cfg(feature = "dimension-2d")]
/// # Safety
/// `out_hits` is null or writable for `capacity` hits.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query2d_hits(
    query: u64,
    out_hits: *mut FfiZoneHit,
    capacity: u32,
    total: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(query, "2D zone query")?;
            match host.queries_2d.get(handle).ok_or_else(stale)? {
                QuerySlot2D::Owned(q) => {
                    // SAFETY: the caller guarantees `out_hits` is null or writable for `capacity` hits.
                    unsafe { write_hits(q.hits(), out_hits, capacity, total) }
                }
                QuerySlot2D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_2d(snapshot, *point, *layers);
                    // SAFETY: the caller guarantees `out_hits` is null or writable for `capacity` hits.
                    unsafe { write_hits(q.hits(), out_hits, capacity, total) }
                }
            }
        })
    })
}

#[cfg(feature = "dimension-3d")]
/// # Safety
/// `out_hits` is null or writable for `capacity` hits.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query3d_hits(
    query: u64,
    out_hits: *mut FfiZoneHit,
    capacity: u32,
    total: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(query, "3D zone query")?;
            match host.queries_3d.get(handle).ok_or_else(stale)? {
                QuerySlot3D::Owned(q) => {
                    // SAFETY: the caller guarantees `out_hits` is null or writable for `capacity` hits.
                    unsafe { write_hits(q.hits(), out_hits, capacity, total) }
                }
                QuerySlot3D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_3d(snapshot, *point, *layers);
                    // SAFETY: the caller guarantees `out_hits` is null or writable for `capacity` hits.
                    unsafe { write_hits(q.hits(), out_hits, capacity, total) }
                }
            }
        })
    })
}
