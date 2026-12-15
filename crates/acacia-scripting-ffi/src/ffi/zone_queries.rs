//! World-scoped committed zone snapshot, buffer, and query handles across FFI.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::cell::Cell;

use acacia_ecs::{Resource, World};
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::FfiZoneQuery2DInfo;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::FfiZoneQuery3DInfo;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::FfiZoneSnapshotInfo;
use acacia_scripting_core::StatusCode;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::abi::{HandleTable, Out};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::ffi::access::ffi_entity;
use acacia_scripting_core::ffi::access::write_world;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::{ZoneContribution, ZoneFieldBlock, ZoneLayerMask, ZoneType};
use acacia_zone::{ZoneError, ZoneErrorCode, ZoneQueryBuffer, Zones};
#[cfg(feature = "dimension-2d")]
use acacia_zone::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{ZoneQuery3D, ZoneSnapshot3D};
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::zone_schema::{clone_binding_in_world, input, output};
use super::zone_schema::{error, invalid, stale, status};

struct ZoneBufferSlot {
    buffer: ZoneQueryBuffer,
    leased: bool,
}

#[cfg(feature = "dimension-2d")]
enum QuerySlot2D {
    Owned(ZoneQuery2D<'static>),
    Leased {
        snapshot: ZoneSnapshot2D,
        point: Vec2,
        layers: ZoneLayerMask,
        buffer: u64,
    },
}

#[cfg(feature = "dimension-3d")]
enum QuerySlot3D {
    Owned(ZoneQuery3D<'static>),
    Leased {
        snapshot: ZoneSnapshot3D,
        point: Vec3,
        layers: ZoneLayerMask,
        buffer: u64,
    },
}

#[derive(Default)]
struct ZoneQueryHost {
    buffers: HandleTable<ZoneBufferSlot>,
    #[cfg(feature = "dimension-2d")]
    snapshots_2d: HandleTable<ZoneSnapshot2D>,
    #[cfg(feature = "dimension-3d")]
    snapshots_3d: HandleTable<ZoneSnapshot3D>,
    #[cfg(feature = "dimension-2d")]
    queries_2d: HandleTable<QuerySlot2D>,
    #[cfg(feature = "dimension-3d")]
    queries_3d: HandleTable<QuerySlot3D>,
}

impl Resource for ZoneQueryHost {}

fn with_query_host(call: impl FnOnce(&mut World, &mut ZoneQueryHost) -> Result<(), ZoneError>) -> StatusCode {
    let result = write_world(|world| {
        if world.get_resource::<ZoneQueryHost>().is_none() {
            world.insert_resource(ZoneQueryHost::default());
        }
        let Some(mut host) = world.remove_resource::<ZoneQueryHost>() else {
            return Err(error(
                ZoneErrorCode::UnavailableContent,
                "zone query host is unavailable",
            ));
        };
        let outcome = call(world, &mut host);
        world.insert_resource(host);
        outcome
    })
    .unwrap_or_else(|| {
        Err(error(
            ZoneErrorCode::WrongThread,
            "zone query operation requires a live control-thread world",
        ))
    });
    status(result)
}

#[cfg(feature = "dimension-2d")]
#[doc(hidden)]
pub fn insert_render_zone_query_2d(world: &mut World, query: ZoneQuery2D<'static>) -> Option<u64> {
    if world.get_resource::<ZoneQueryHost>().is_none() {
        world.insert_resource(ZoneQueryHost::default());
    }
    world
        .get_resource_mut::<ZoneQueryHost>()
        .expect("zone query host just inserted")
        .queries_2d
        .insert(QuerySlot2D::Owned(query))
}

#[cfg(feature = "dimension-3d")]
#[doc(hidden)]
pub fn insert_render_zone_query_3d(world: &mut World, query: ZoneQuery3D<'static>) -> Option<u64> {
    if world.get_resource::<ZoneQueryHost>().is_none() {
        world.insert_resource(ZoneQueryHost::default());
    }
    world
        .get_resource_mut::<ZoneQueryHost>()
        .expect("zone query host just inserted")
        .queries_3d
        .insert(QuerySlot3D::Owned(query))
}

fn insert_handle<T>(table: &mut HandleTable<T>, value: T, what: &str) -> Result<u64, ZoneError> {
    table.insert(value).ok_or_else(|| {
        error(
            ZoneErrorCode::UnavailableContent,
            format!("{what} handle table is full"),
        )
    })
}

fn require_handle(handle: u64, what: &str) -> Result<u64, ZoneError> {
    if handle == 0 {
        return Err(invalid(format!("{what} handle is null")));
    }
    Ok(handle)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn snapshot_info(revision: u64, zone_count: usize) -> Result<FfiZoneSnapshotInfo, ZoneError> {
    Ok(FfiZoneSnapshotInfo {
        revision,
        zone_count: u32::try_from(zone_count).map_err(|_| invalid("zone count overflow"))?,
        _pad0: 0,
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
trait FfiZoneQueryOps {
    fn contributions(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<Vec<ZoneContribution<ZoneFieldBlock>>, ZoneError>;

    fn resolve(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        base: ZoneFieldBlock,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<ZoneFieldBlock, ZoneError>;
}

#[cfg(feature = "dimension-2d")]
impl FfiZoneQueryOps for ZoneQuery2D<'_> {
    fn contributions(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<Vec<ZoneContribution<ZoneFieldBlock>>, ZoneError> {
        ZoneQuery2D::contributions(self, binding, eligibility)
    }

    fn resolve(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        base: ZoneFieldBlock,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<ZoneFieldBlock, ZoneError> {
        ZoneQuery2D::resolve(self, binding, base, eligibility)
    }
}

#[cfg(feature = "dimension-3d")]
impl FfiZoneQueryOps for ZoneQuery3D<'_> {
    fn contributions(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<Vec<ZoneContribution<ZoneFieldBlock>>, ZoneError> {
        ZoneQuery3D::contributions(self, binding, eligibility)
    }

    fn resolve(
        &self,
        binding: &ZoneType<ZoneFieldBlock>,
        base: ZoneFieldBlock,
        eligibility: Option<&dyn Fn(&ZoneFieldBlock) -> bool>,
    ) -> Result<ZoneFieldBlock, ZoneError> {
        ZoneQuery3D::resolve(self, binding, base, eligibility)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
unsafe fn parse_eligibility<'a>(ptr: *const u8, len: u32) -> Result<Option<&'a [u8]>, ZoneError> {
    if ptr.is_null() && len == 0 {
        return Ok(None);
    }
    let len = i32::try_from(len).map_err(|_| invalid("eligibility length is too large"))?;
    // SAFETY: caller guarantees ptr points to len readable bytes.
    let mask = unsafe { slice(ptr, len) }.map_err(|err| invalid(err.to_string()))?;
    if mask.iter().any(|&flag| flag > 1) {
        return Err(invalid("eligibility mask entries must be 0 or 1"));
    }
    Ok(Some(mask))
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn validate_eligibility_mask<'a, Q: FfiZoneQueryOps>(
    query: &Q,
    binding: &ZoneType<ZoneFieldBlock>,
    mask: Option<&'a [u8]>,
) -> Result<Option<&'a [u8]>, ZoneError> {
    let Some(mask) = mask else {
        return Ok(None);
    };
    let raw = query.contributions(binding, None)?;
    if mask.len() != raw.len() {
        return Err(invalid(format!(
            "eligibility mask length ({}) does not match raw contribution count ({})",
            mask.len(),
            raw.len()
        )));
    }
    Ok(Some(mask))
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn encode_contributions(rows: &[ZoneContribution<ZoneFieldBlock>]) -> Result<Vec<u8>, ZoneError> {
    const HEADER_SIZE: usize = 56;
    let count = u32::try_from(rows.len()).map_err(|_| invalid("contribution count overflow"))?;
    let mut blocks = Vec::new();
    let mut headers = Vec::with_capacity(rows.len() * HEADER_SIZE);
    for row in rows {
        let block = Vec::<u8>::try_from(&row.value)?;
        let offset = u32::try_from(blocks.len()).map_err(|_| invalid("contribution payload overflow"))?;
        let block_len = u32::try_from(block.len()).map_err(|_| invalid("contribution block overflow"))?;
        let source = ffi_entity(row.source).0;
        let profile_id = *row.profile.id().uuid().as_bytes();
        headers.extend_from_slice(&source.to_le_bytes());
        headers.extend_from_slice(&profile_id);
        headers.extend_from_slice(&row.resolved_weight.to_le_bytes());
        headers.extend_from_slice(&row.factor.to_le_bytes());
        headers.extend_from_slice(&row.priority.to_le_bytes());
        headers.extend_from_slice(&offset.to_le_bytes());
        headers.extend_from_slice(&block_len.to_le_bytes());
        headers.push(u8::from(row.is_global));
        headers.extend_from_slice(&[0_u8; 7]);
        blocks.extend_from_slice(&block);
    }
    let mut bytes = Vec::with_capacity(8 + headers.len() + blocks.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes.extend_from_slice(&headers);
    bytes.extend_from_slice(&blocks);
    Ok(bytes)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
unsafe fn write_contributions<Q: FfiZoneQueryOps>(
    query: &Q,
    binding: &ZoneType<ZoneFieldBlock>,
    mask: Option<&[u8]>,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> Result<(), ZoneError> {
    let bytes = if let Some(mask) = validate_eligibility_mask(query, binding, mask)? {
        let idx = Cell::new(0_usize);
        let pred = |_: &ZoneFieldBlock| {
            let keep = mask[idx.get()] != 0;
            idx.set(idx.get() + 1);
            keep
        };
        let rows = query.contributions(binding, Some(&pred))?;
        encode_contributions(&rows)?
    } else {
        let rows = query.contributions(binding, None)?;
        encode_contributions(&rows)?
    };
    // SAFETY: caller provides writable output buffer and required length slot.
    unsafe { output(out_ptr, capacity, required, &bytes) }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
unsafe fn write_resolved<Q: FfiZoneQueryOps>(
    query: &Q,
    binding: &ZoneType<ZoneFieldBlock>,
    base_bytes: &[u8],
    mask: Option<&[u8]>,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> Result<(), ZoneError> {
    let base = ZoneFieldBlock::try_from((binding, base_bytes))?;
    let resolved = if let Some(mask) = validate_eligibility_mask(query, binding, mask)? {
        let idx = Cell::new(0_usize);
        let pred = |_: &ZoneFieldBlock| {
            let keep = mask[idx.get()] != 0;
            idx.set(idx.get() + 1);
            keep
        };
        query.resolve(binding, base, Some(&pred))?
    } else {
        query.resolve(binding, base, None)?
    };
    let bytes = Vec::<u8>::try_from(&resolved)?;
    // SAFETY: caller provides writable output buffer and required length slot.
    unsafe { output(out_ptr, capacity, required, &bytes) }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_prepare() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = write_world(|world| {
            Zones::prepare(world);
            Ok(())
        })
        .unwrap_or_else(|| {
            Err(error(
                ZoneErrorCode::WrongThread,
                "zone prepare requires a live control-thread world",
            ))
        });
        status(result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query_buffer_create(capacity: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query buffer output is null")));
        }
        let capacity = match usize::try_from(capacity) {
            Ok(capacity) => capacity,
            Err(_) => return status(Err(invalid("query buffer capacity exceeds platform range"))),
        };
        with_query_host(|_, host| {
            let handle = insert_handle(
                &mut host.buffers,
                ZoneBufferSlot {
                    buffer: ZoneQueryBuffer::new(capacity),
                    leased: false,
                },
                "zone query buffer",
            )?;
            out.write(handle);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query_buffer_reserve(buffer: u64, capacity: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let capacity = match usize::try_from(capacity) {
            Ok(capacity) => capacity,
            Err(_) => return status(Err(invalid("query buffer capacity exceeds platform range"))),
        };
        with_query_host(|_, host| {
            let handle = require_handle(buffer, "zone query buffer")?;
            let slot = host.buffers.get_mut(handle).ok_or_else(stale)?;
            if slot.leased {
                return Err(invalid(
                    "cannot resize zone query buffer while an active query leases it",
                ));
            }
            slot.buffer.reserve(capacity);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query_buffer_info(buffer: u64, out_capacity: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_capacity.is_null() {
            return status(Err(invalid("query buffer capacity output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(buffer, "zone query buffer")?;
            let slot = host.buffers.get(handle).ok_or_else(stale)?;
            let cap = u32::try_from(slot.buffer.capacity()).unwrap_or(u32::MAX);
            out_capacity.write(cap);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query_buffer_release(buffer: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(buffer, "zone query buffer")?;
            let slot = host.buffers.get(handle).ok_or_else(stale)?;
            if slot.leased {
                return Err(invalid(
                    "cannot release zone query buffer while an active query leases it",
                ));
            }
            host.buffers.remove(handle).ok_or_else(stale)?;
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot2d_acquire(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("snapshot output is null")));
        }
        with_query_host(|world, host| {
            let snapshot = Zones::snapshot_2d(world);
            out.write(insert_handle(&mut host.snapshots_2d, snapshot, "2D zone snapshot")?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot2d_info(snapshot: u64, out: Out<'_, FfiZoneSnapshotInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("snapshot info output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            let snap = host.snapshots_2d.get(handle).ok_or_else(stale)?;
            out.write(snapshot_info(snap.revision(), snap.zone_count())?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot2d_release(snapshot: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            host.snapshots_2d.remove(handle).ok_or_else(stale)?;
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot2d_query(
    snapshot: u64,
    point: Vec2,
    layers: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            let snap = host.snapshots_2d.get(handle).ok_or_else(stale)?;
            let query = snap.query(point, ZoneLayerMask::new(layers))?;
            out.write(insert_handle(
                &mut host.queries_2d,
                QuerySlot2D::Owned(query),
                "2D zone query",
            )?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot2d_query_into(
    snapshot: u64,
    point: Vec2,
    layers: u32,
    buffer: u64,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query output is null")));
        }
        with_query_host(|_, host| {
            let snap_handle = require_handle(snapshot, "zone snapshot")?;
            let buf_handle = require_handle(buffer, "zone query buffer")?;
            let snap = host.snapshots_2d.get(snap_handle).ok_or_else(stale)?.clone();
            let slot = host.buffers.get_mut(buf_handle).ok_or_else(stale)?;
            if slot.leased {
                return Err(invalid("zone query buffer is already leased by an active query"));
            }
            let mask = ZoneLayerMask::new(layers);
            let query_result = snap.query_into(point, mask, &mut slot.buffer).map(|_| ());
            query_result?;
            let handle = insert_handle(
                &mut host.queries_2d,
                QuerySlot2D::Leased {
                    snapshot: snap,
                    point,
                    layers: mask,
                    buffer: buf_handle,
                },
                "2D zone query",
            )?;
            slot.leased = true;
            out.write(handle);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query2d_info(query: u64, out: Out<'_, FfiZoneQuery2DInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query info output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(query, "2D zone query")?;
            let info = match host.queries_2d.get(handle).ok_or_else(stale)? {
                QuerySlot2D::Owned(q) => FfiZoneQuery2DInfo {
                    snapshot_revision: q.snapshot_revision(),
                    point: q.point(),
                    layers: q.layers().value(),
                    _pad0: 0,
                },
                QuerySlot2D::Leased {
                    snapshot,
                    point,
                    layers,
                    ..
                } => FfiZoneQuery2DInfo {
                    snapshot_revision: snapshot.revision(),
                    point: *point,
                    layers: layers.value(),
                    _pad0: 0,
                },
            };
            out.write(info);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-2d")]
/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query2d_contributions(
    query: u64,
    binding: u64,
    eligibility_ptr: *const u8,
    eligibility_len: u32,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees readability of eligibility span.
        let mask = match unsafe { parse_eligibility(eligibility_ptr, eligibility_len) } {
            Ok(mask) => mask,
            Err(err) => return status(Err(err)),
        };
        with_query_host(|world, host| {
            let q_handle = require_handle(query, "2D zone query")?;
            let b_handle = require_handle(binding, "zone type binding")?;
            let binding = clone_binding_in_world(world, b_handle)?;
            match host.queries_2d.get(q_handle).ok_or_else(stale)? {
                QuerySlot2D::Owned(q) => {
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_contributions(q, &binding, mask, out_ptr, capacity, required) }
                }
                QuerySlot2D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_2d(snapshot, *point, *layers);
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_contributions(&q, &binding, mask, out_ptr, capacity, required) }
                }
            }
        })
    })
}

#[cfg(feature = "dimension-2d")]
/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query2d_resolve(
    query: u64,
    binding: u64,
    base_ptr: *const u8,
    base_len: u32,
    eligibility_ptr: *const u8,
    eligibility_len: u32,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees readability of input spans.
        let (base_bytes, mask) = match (unsafe { input(base_ptr, base_len) }, unsafe {
            parse_eligibility(eligibility_ptr, eligibility_len)
        }) {
            (Ok(base), Ok(mask)) => (base, mask),
            (Err(err), _) | (_, Err(err)) => return status(Err(err)),
        };
        with_query_host(|world, host| {
            let q_handle = require_handle(query, "2D zone query")?;
            let b_handle = require_handle(binding, "zone type binding")?;
            let binding = clone_binding_in_world(world, b_handle)?;
            match host.queries_2d.get(q_handle).ok_or_else(stale)? {
                QuerySlot2D::Owned(q) => {
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_resolved(q, &binding, base_bytes, mask, out_ptr, capacity, required) }
                }
                QuerySlot2D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_2d(snapshot, *point, *layers);
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_resolved(&q, &binding, base_bytes, mask, out_ptr, capacity, required) }
                }
            }
        })
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query2d_release(query: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(query, "2D zone query")?;
            if let QuerySlot2D::Leased { buffer, .. } = host.queries_2d.remove(handle).ok_or_else(stale)?
                && let Some(slot) = host.buffers.get_mut(buffer)
            {
                slot.leased = false;
            }
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot3d_acquire(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("snapshot output is null")));
        }
        with_query_host(|world, host| {
            let snapshot = Zones::snapshot_3d(world);
            out.write(insert_handle(&mut host.snapshots_3d, snapshot, "3D zone snapshot")?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot3d_info(snapshot: u64, out: Out<'_, FfiZoneSnapshotInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("snapshot info output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            let snap = host.snapshots_3d.get(handle).ok_or_else(stale)?;
            out.write(snapshot_info(snap.revision(), snap.zone_count())?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot3d_release(snapshot: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            host.snapshots_3d.remove(handle).ok_or_else(stale)?;
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot3d_query(
    snapshot: u64,
    point: Vec3,
    layers: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(snapshot, "zone snapshot")?;
            let snap = host.snapshots_3d.get(handle).ok_or_else(stale)?;
            let query = snap.query(point, ZoneLayerMask::new(layers))?;
            out.write(insert_handle(
                &mut host.queries_3d,
                QuerySlot3D::Owned(query),
                "3D zone query",
            )?);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_snapshot3d_query_into(
    snapshot: u64,
    point: Vec3,
    layers: u32,
    buffer: u64,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query output is null")));
        }
        with_query_host(|_, host| {
            let snap_handle = require_handle(snapshot, "zone snapshot")?;
            let buf_handle = require_handle(buffer, "zone query buffer")?;
            let snap = host.snapshots_3d.get(snap_handle).ok_or_else(stale)?.clone();
            let slot = host.buffers.get_mut(buf_handle).ok_or_else(stale)?;
            if slot.leased {
                return Err(invalid("zone query buffer is already leased by an active query"));
            }
            let mask = ZoneLayerMask::new(layers);
            let query_result = snap.query_into(point, mask, &mut slot.buffer).map(|_| ());
            query_result?;
            let handle = insert_handle(
                &mut host.queries_3d,
                QuerySlot3D::Leased {
                    snapshot: snap,
                    point,
                    layers: mask,
                    buffer: buf_handle,
                },
                "3D zone query",
            )?;
            slot.leased = true;
            out.write(handle);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query3d_info(query: u64, out: Out<'_, FfiZoneQuery3DInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("query info output is null")));
        }
        with_query_host(|_, host| {
            let handle = require_handle(query, "3D zone query")?;
            let info = match host.queries_3d.get(handle).ok_or_else(stale)? {
                QuerySlot3D::Owned(q) => FfiZoneQuery3DInfo {
                    snapshot_revision: q.snapshot_revision(),
                    point: q.point(),
                    layers: q.layers().value(),
                },
                QuerySlot3D::Leased {
                    snapshot,
                    point,
                    layers,
                    ..
                } => FfiZoneQuery3DInfo {
                    snapshot_revision: snapshot.revision(),
                    point: *point,
                    layers: layers.value(),
                },
            };
            out.write(info);
            Ok(())
        })
    })
}

#[cfg(feature = "dimension-3d")]
/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query3d_contributions(
    query: u64,
    binding: u64,
    eligibility_ptr: *const u8,
    eligibility_len: u32,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees readability of eligibility span.
        let mask = match unsafe { parse_eligibility(eligibility_ptr, eligibility_len) } {
            Ok(mask) => mask,
            Err(err) => return status(Err(err)),
        };
        with_query_host(|world, host| {
            let q_handle = require_handle(query, "3D zone query")?;
            let b_handle = require_handle(binding, "zone type binding")?;
            let binding = clone_binding_in_world(world, b_handle)?;
            match host.queries_3d.get(q_handle).ok_or_else(stale)? {
                QuerySlot3D::Owned(q) => {
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_contributions(q, &binding, mask, out_ptr, capacity, required) }
                }
                QuerySlot3D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_3d(snapshot, *point, *layers);
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_contributions(&q, &binding, mask, out_ptr, capacity, required) }
                }
            }
        })
    })
}

#[cfg(feature = "dimension-3d")]
/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_query3d_resolve(
    query: u64,
    binding: u64,
    base_ptr: *const u8,
    base_len: u32,
    eligibility_ptr: *const u8,
    eligibility_len: u32,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees readability of input spans.
        let (base_bytes, mask) = match (unsafe { input(base_ptr, base_len) }, unsafe {
            parse_eligibility(eligibility_ptr, eligibility_len)
        }) {
            (Ok(base), Ok(mask)) => (base, mask),
            (Err(err), _) | (_, Err(err)) => return status(Err(err)),
        };
        with_query_host(|world, host| {
            let q_handle = require_handle(query, "3D zone query")?;
            let b_handle = require_handle(binding, "zone type binding")?;
            let binding = clone_binding_in_world(world, b_handle)?;
            match host.queries_3d.get(q_handle).ok_or_else(stale)? {
                QuerySlot3D::Owned(q) => {
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_resolved(q, &binding, base_bytes, mask, out_ptr, capacity, required) }
                }
                QuerySlot3D::Leased {
                    snapshot,
                    point,
                    layers,
                    buffer,
                } => {
                    let slot = host.buffers.get_mut(*buffer).ok_or_else(stale)?;
                    let q = slot.buffer.view_3d(snapshot, *point, *layers);
                    // SAFETY: caller provides writable output buffer and required length slot.
                    unsafe { write_resolved(&q, &binding, base_bytes, mask, out_ptr, capacity, required) }
                }
            }
        })
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_query3d_release(query: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_query_host(|_, host| {
            let handle = require_handle(query, "3D zone query")?;
            if let QuerySlot3D::Leased { buffer, .. } = host.queries_3d.remove(handle).ok_or_else(stale)?
                && let Some(slot) = host.buffers.get_mut(buffer)
            {
                slot.leased = false;
            }
            Ok(())
        })
    })
}

#[cfg(test)]
#[path = "../tests/ffi/zone/queries.rs"]
mod tests;
