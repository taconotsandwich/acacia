use std::cell::RefCell;

use acacia_core::ComponentTypeId;

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiComponentTypeId};

/// An in-progress batched query over archetype tables.
struct ActiveQuery {
    /// The component types requested by the caller.
    requested: Vec<ComponentTypeId>,
    /// Indices of archetype tables that match (contain all requested types).
    matched_tables: Vec<usize>,
    /// Current cursor position within `matched_tables`.
    cursor: usize,
}

thread_local! {
    static QUERIES: RefCell<Vec<Option<ActiveQuery>>> = const { RefCell::new(Vec::new()) };
}

/// Allocate a slot in the thread-local query vec, reusing a `None` slot if
/// available. Returns the index.
fn alloc_slot(query: ActiveQuery) -> usize {
    QUERIES.with(|q| {
        let mut vec = q.borrow_mut();
        // Try to find an empty slot.
        for (i, slot) in vec.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(query);
                return i;
            }
        }
        // No empty slot; push a new one.
        let idx = vec.len();
        vec.push(Some(query));
        idx
    })
}

/// Begin a batched query. Scans all archetype tables and collects the indices
/// of those that contain every component in `type_ids[0..count]`.
///
/// On success, writes the query handle to `*out_handle` and returns
/// `StatusCode::Ok`. The handle must later be passed to `acacia_query_end` to
/// release resources.
///
/// **World mutation invariant**: The world must not be structurally modified
/// (no entity spawns/destroys that create new archetypes) between
/// `acacia_query_begin` and `acacia_query_end`. Structural changes may
/// invalidate the cached table indices, leading to undefined behavior.
///
/// # Safety
///
/// `type_ids` must point to at least `count` valid `FfiComponentTypeId` values.
/// `out_handle` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_query_begin(
    type_ids: *const FfiComponentTypeId,
    count: u32,
    out_handle: *mut u32,
) -> StatusCode {
    tracing::trace!("acacia_query_begin called count={}", count,);

    if type_ids.is_null() || out_handle.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }

    let requested: Vec<ComponentTypeId> = (0..count as usize)
        .map(|i| ComponentTypeId::from(unsafe { *type_ids.add(i) }))
        .collect();

    let matched = match with_world(|world| {
        let mut matched_tables = Vec::new();
        for (i, table) in world.archetypes().tables_iter().enumerate() {
            if table.is_empty() {
                continue;
            }
            let all_present = requested.iter().all(|cid| table.has_component(*cid));
            if all_present {
                matched_tables.push(i);
            }
        }
        matched_tables
    }) {
        Some(m) => m,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };

    let query = ActiveQuery {
        requested,
        matched_tables: matched,
        cursor: 0,
    };

    let handle = alloc_slot(query);
    unsafe { *out_handle = handle as u32 };
    StatusCode::Ok
}

/// Advance to the next matched archetype table in the query.
///
/// For each requested component type (in the same order as passed to
/// `acacia_query_begin`), writes the column data pointer into
/// `out_ptrs[i]`, the element byte size into `out_sizes[i]`, and the number
/// of rows (entities) into `*out_count`.
///
/// Returns `FfiBool::TRUE` if a table was available, `FfiBool::FALSE` when
/// the query is exhausted (no more tables).
///
/// # Safety
///
/// `out_ptrs` must point to at least N writable `*const u8` entries (where N
/// is the component count from `acacia_query_begin`). `out_sizes` must point
/// to at least N writable `u32` entries. `out_count` must point to a
/// writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_query_next_archetype(
    handle: u32,
    out_ptrs: *mut *const u8,
    out_sizes: *mut u32,
    out_count: *mut u32,
) -> FfiBool {
    tracing::trace!("acacia_query_next_archetype called handle={}", handle,);

    if out_ptrs.is_null() || out_sizes.is_null() || out_count.is_null() {
        set_last_error("null pointer argument");
        return FfiBool::FALSE;
    }

    // Extract the table index and requested types from the query slot.
    let step = QUERIES.with(|q| {
        let mut vec = q.borrow_mut();
        let slot = match vec.get_mut(handle as usize) {
            Some(Some(query)) => query,
            _ => return None,
        };
        if slot.cursor >= slot.matched_tables.len() {
            return None;
        }
        let table_idx = slot.matched_tables[slot.cursor];
        slot.cursor += 1;
        // Clone is acceptable: `requested` is typically 1-4 elements and we
        // need it outside the RefCell borrow so we can call `with_world` below
        // without a nested borrow.
        Some((table_idx, slot.requested.clone()))
    });

    let (table_idx, requested) = match step {
        Some(s) => s,
        None => return FfiBool::FALSE,
    };

    // Read from the world using the table index.
    let ok = with_world(|world| {
        let table = world.archetypes().tables_slice().get(table_idx);
        let table = match table {
            Some(t) => t,
            None => return false,
        };

        unsafe { *out_count = table.len() as u32 };

        for (i, cid) in requested.iter().enumerate() {
            match table.column_raw_parts(*cid) {
                Some((data, item_size)) => unsafe {
                    *out_ptrs.add(i) = data;
                    *out_sizes.add(i) = item_size as u32;
                },
                None => return false,
            }
        }
        true
    });

    match ok {
        Some(true) => FfiBool::TRUE,
        _ => FfiBool::FALSE,
    }
}

/// End a query and release its resources.
///
/// After this call, `handle` is invalid and must not be reused (until a new
/// `acacia_query_begin` happens to allocate the same slot).
#[no_mangle]
pub extern "C" fn acacia_query_end(handle: u32) {
    tracing::trace!("acacia_query_end called handle={}", handle);
    QUERIES.with(|q| {
        let mut vec = q.borrow_mut();
        if let Some(slot) = vec.get_mut(handle as usize) {
            *slot = None;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_ecs::world::World;

    #[test]
    fn begin_and_end_query_no_crash() {
        let mut world = World::new();
        set_world_ptr(&mut world as *mut World);

        let type_ids: [FfiComponentTypeId; 0] = [];
        let mut handle: u32 = u32::MAX;
        let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 0, &mut handle as *mut u32) };
        assert_eq!(status, StatusCode::Ok);
        acacia_query_end(handle);

        clear_world_ptr();
    }

    #[test]
    fn empty_query_returns_false_immediately() {
        let mut world = World::new();
        set_world_ptr(&mut world as *mut World);

        // Create a query for an unregistered component -- no tables will match.
        let type_ids = [FfiComponentTypeId(0xDEAD_BEEF)];
        let mut handle: u32 = u32::MAX;
        let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 1, &mut handle as *mut u32) };
        assert_eq!(status, StatusCode::Ok);

        let mut ptrs: [*const u8; 1] = [std::ptr::null()];
        let mut sizes: [u32; 1] = [0];
        let mut count: u32 = 0;
        let has_next = unsafe {
            acacia_query_next_archetype(
                handle,
                ptrs.as_mut_ptr(),
                sizes.as_mut_ptr(),
                &mut count as *mut u32,
            )
        };
        assert_eq!(has_next, FfiBool::FALSE);

        acacia_query_end(handle);
        clear_world_ptr();
    }

    #[test]
    fn query_returns_typed_column_raw_parts() {
        #[derive(acacia_ecs::Component)]
        #[repr(C)]
        struct TestPosition {
            x: u32,
        }

        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, TestPosition { x: 17 });
        set_world_ptr(&mut world as *mut World);

        let type_ids = [FfiComponentTypeId(ComponentTypeId::of::<TestPosition>().0)];
        let mut handle = u32::MAX;
        let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 1, &mut handle) };
        assert_eq!(status, StatusCode::Ok);

        let mut ptrs = [std::ptr::null(); 1];
        let mut sizes = [0; 1];
        let mut count = 0;
        let has_next = unsafe {
            acacia_query_next_archetype(handle, ptrs.as_mut_ptr(), sizes.as_mut_ptr(), &mut count)
        };
        assert_eq!(has_next, FfiBool::TRUE);
        assert_eq!(count, 1);
        assert_eq!(sizes[0] as usize, std::mem::size_of::<TestPosition>());
        assert_eq!(unsafe { (*ptrs[0].cast::<TestPosition>()).x }, 17);

        acacia_query_end(handle);
        clear_world_ptr();
    }
}
