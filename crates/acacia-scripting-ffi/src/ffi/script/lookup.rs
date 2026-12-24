use acacia_ffi_abi::{Out, copy_truncating, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::script_teardown::{is_script_attachment_retiring, is_script_entity_retiring};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiEntity, ManagedScriptStore, StatusCode, report};

/// Collect the managed GC handles of every live script instance attached to
/// `entity`, in dispatch order.
///
/// `ManagedScriptStore` is the single source of truth shared by lookup,
/// dispatch, teardown, and field access. The result contains one live entry per
/// registered script type on the entity. Neutralized placeholders
/// (`gc_handle == 0`) are skipped. Ordering is deterministic: script types use
/// `(execution_order, registration index)`, the same key dispatch sorts by, so
/// plural lookups observe scripts in the order they run.
///
/// Pass `out_handles = null` (or a too-small `capacity`) to learn the count via
/// `out_count`, then re-call with a buffer of at least that size. On success the
/// first `min(count, capacity)` handles are written to `out_handles` and the
/// total is written to `out_count`.
///
/// Failure modes leave `*out_count` zeroed and return:
/// - [`StatusCode::InvalidArgument`] if `out_count` is null or `out_handles`
///   is misaligned;
/// - [`StatusCode::EntityDead`] if `entity` is not alive;
/// - [`StatusCode::InternalError`] if no world pointer is installed on this
///   thread (e.g. called off the engine's script thread) — the caller observes a
///   count of 0 and treats it as "no scripts findable from here".
///
/// # Safety
///
/// `out_handles` must be null, or point to at least `capacity` writable `u64`
/// slots. Nothing is retained past the call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_collect_handles(
    entity: FfiEntity,
    out_handles: *mut u64,
    capacity: i32,
    mut out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            set_last_error("out_count pointer is null");
            return StatusCode::InvalidArgument;
        }
        // Zero the count first: every early return below leaves a well-defined
        // "nothing to read" result the caller can trust without inspecting status.
        out_count.reborrow().write(0);

        // SAFETY: the `# Safety` contract gives a non-null `out_handles` at least `capacity`
        // writable u64 slots.
        let out_handles = match unsafe { query_out_slice(out_handles, capacity.max(0)) } {
            Ok(out) => out,
            Err(err) => return report("out_handles", err),
        };

        let resolved = read_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return Err(StatusCode::EntityDead);
            }
            if is_script_entity_retiring(world, e) {
                return Ok(Vec::new());
            }

            if let Some(handles) = crate::systems::indexed_handles_for_entity(world, e, false) {
                return Ok(handles);
            }

            let (Some(stm), Some(store)) = (
                world.get_resource::<ScriptTypeMap>(),
                world.get_resource::<ManagedScriptStore>(),
            ) else {
                // No managed script runtime on this world: no scripts to find. This
                // is a success with an empty result, not an error.
                return Ok(Vec::new());
            };

            // Gather (execution_order, registration_index, gc_handle) for each live
            // script entry on the entity, then order by the dispatch sort key so
            // callers observe scripts in run order.
            let mut collected: Vec<(i32, usize, u64)> = Vec::new();
            for (reg_index, script_type_id) in stm.iter_script_types().enumerate() {
                let Some(entry) = store.get(e, *script_type_id) else {
                    continue;
                };
                if crate::systems::is_script_retiring(world, e, *script_type_id)
                    || is_script_attachment_retiring(world, e, *script_type_id, entry.attachment_identity())
                {
                    continue;
                }
                let slot = entry.slot();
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

        // One entity's script handles are far fewer than i32::MAX.
        out_count.write(copy_truncating(out_handles, &handles).required as i32);
        StatusCode::Ok
    })
}
