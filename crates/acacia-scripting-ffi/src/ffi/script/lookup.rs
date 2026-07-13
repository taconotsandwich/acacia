use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Collect the managed GC handles of every live script instance attached to
/// `entity`, in dispatch order.
///
/// This is the authoritative "which scripts are on this entity" query that
/// replaces the managed `ManagedComponentStore`: the `ScriptSlot` stored in each
/// script type's ECS column is the single source of truth for a script's managed
/// handle, so a handle read here is exactly the one dispatch, teardown, and the
/// field-blob accessor already use. There is no parallel managed map that could
/// go stale relative to it.
///
/// The result set matches the dispatch set walked by
/// `collect_script_slots_into`: one entry per registered script *type* present
/// on the entity (its base `ScriptSlot`), with neutralized placeholders
/// (`gc_handle == 0`, e.g. a freshly cloned slot awaiting its managed shell)
/// skipped. Ordering is deterministic: script types are ordered by
/// `(execution_order, registration index)`, the same key dispatch sorts by, so
/// plural lookups observe scripts in the order they run.
///
/// Pass `out_handles = null` (or a too-small `capacity`) to learn the count via
/// `out_count`, then re-call with a buffer of at least that size. On success the
/// first `min(count, capacity)` handles are written to `out_handles` and the
/// total is written to `out_count`.
///
/// Failure modes leave `*out_count` zeroed and return:
/// - [`StatusCode::InvalidArgument`] if `out_count` is null;
/// - [`StatusCode::EntityDead`] if `entity` is not alive;
/// - [`StatusCode::InternalError`] if no world pointer is installed on this
///   thread (e.g. called off the engine's script thread) — the caller observes a
///   count of 0 and treats it as "no scripts findable from here".
///
/// # Safety
///
/// `out_count` must be null or point to a writable `i32`. `out_handles` must be
/// null, or point to at least `capacity` writable `u64` slots. Nothing is
/// retained past the call.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_collect_handles(
    entity: FfiEntity,
    out_handles: *mut u64,
    capacity: i32,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("out_count pointer is null");
        return StatusCode::InvalidArgument;
    }
    // Zero the count first: every early return below leaves a well-defined
    // "nothing to read" result the caller can trust without inspecting status.
    unsafe {
        out_count.write(0);
    }

    let capacity = capacity.max(0) as usize;

    let resolved = read_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }

        if let Some(handles) = crate::systems::indexed_handles_for_entity(world, e, false) {
            return Ok(handles);
        }

        let Some(stm) = world.get_resource::<ScriptTypeMap>() else {
            // No managed script runtime on this world: no scripts to find. This
            // is a success with an empty result, not an error.
            return Ok(Vec::new());
        };

        // Gather (execution_order, registration_index, gc_handle) for each live
        // base script slot on the entity, then order by the dispatch sort key so
        // callers observe scripts in run order.
        let mut collected: Vec<(i32, usize, u64)> = Vec::new();
        for (reg_index, (comp_id, script_type_id)) in stm.iter_script_components().enumerate() {
            let comp_id: ComponentTypeId = *comp_id;
            if !world.has_component_by_id(e, comp_id) {
                continue;
            }
            // Read the fixed-size base `ScriptSlot` out of its archetype column.
            let mut slot = std::mem::MaybeUninit::<ScriptSlot>::uninit();
            let copied = unsafe {
                world.get_component_bytes_by_id(
                    e,
                    comp_id,
                    slot.as_mut_ptr().cast::<u8>(),
                    std::mem::size_of::<ScriptSlot>(),
                )
            };
            if copied != Some(std::mem::size_of::<ScriptSlot>()) {
                continue;
            }
            // SAFETY: `get_component_bytes_by_id` returned the full `ScriptSlot`
            // size, so every byte was copied and the value is initialized.
            let slot = unsafe { slot.assume_init() };
            // A zero handle is a pending/neutralized placeholder, never a live
            // managed instance — skip it exactly as dispatch and teardown do.
            if slot.gc_handle == 0 {
                continue;
            }
            let execution_order = stm.execution_order(*script_type_id);
            collected.push((execution_order, reg_index, slot.gc_handle));
        }
        collected.sort_by_key(|(order, reg_index, _)| (*order, *reg_index));
        Ok(collected.into_iter().map(|(_, _, gc)| gc).collect())
    });

    let handles: Vec<u64> = match resolved {
        Some(Ok(handles)) => handles,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };

    let count = handles.len();
    unsafe {
        out_count.write(count as i32);
    }
    if !out_handles.is_null() {
        let writable = count.min(capacity);
        unsafe {
            std::ptr::copy_nonoverlapping(handles.as_ptr(), out_handles, writable);
        }
    }
    StatusCode::Ok
}
