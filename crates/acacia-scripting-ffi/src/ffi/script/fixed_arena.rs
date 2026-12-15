//! Managed access to the paged fixed-field arena.
//!
//! Native hosts resolve each 128 KiB page's base address once through
//! [`acacia_script_fixed_arena_page_address`] and read/write live attachment
//! slots via `(page, word_offset, len, generation)` delivered on attach and phase
//! dispatch or looked up via [`acacia_script_fixed_arena_slot_lookup`]. Writes
//! made in place reach the mutation journal through
//! [`acacia_script_fixed_fields_publish`].

use acacia_script_fields::fixed_field_arena::fixed_arena_page_base;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ManagedScriptStore, StatusCode};

/// `u64` words in one [`acacia_script_fixed_fields_publish`] record: entity
/// bits, script type ID, layout ID, attachment identity, field ID.
pub const FIXED_FIELD_PUBLISH_RECORD_WORDS: usize = 5;

/// Write the base address of fixed-field arena page `page`.
///
/// Page bases remain valid for the life of the process once allocated.
///
/// # Safety
///
/// `out_address` must be null or point to writable `u64` storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_arena_page_address(page: u16, out_address: *mut u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_address.is_null() {
            set_last_error("arena page address output must be valid");
            return StatusCode::InvalidArgument;
        }
        let Some(base) = fixed_arena_page_base(page) else {
            set_last_error("fixed-field arena page is not allocated");
            return StatusCode::InvalidArgument;
        };
        // SAFETY: `out_address` was rejected above when null, and the `# Safety`
        // contract makes any other value point to writable `u64` storage.
        unsafe { *out_address = base.expose_provenance() as u64 };
        StatusCode::Ok
    })
}

/// Look up the fixed-field arena slot coordinates of one exact managed attachment.
///
/// # Safety
///
/// `out_page`, `out_word_offset`, `out_len`, and `out_generation` must each be
/// null or point to writable storage of their type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_arena_slot_lookup(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    out_page: *mut u16,
    out_word_offset: *mut u16,
    out_len: *mut u32,
    out_generation: *mut u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_page.is_null()
            || out_word_offset.is_null()
            || out_len.is_null()
            || out_generation.is_null()
            || attachment_identity == 0
        {
            set_last_error("slot outputs and attachment identity must be valid");
            return StatusCode::InvalidArgument;
        }
        read_world(|world| {
            let entity = acacia_core::Entity::from(entity);
            if !world.is_alive(entity) {
                return StatusCode::EntityDead;
            }
            let Some(store) = world.get_resource::<ManagedScriptStore>() else {
                return StatusCode::ScriptNotFound;
            };
            let Some(entry) = store.get(entity, ScriptTypeId::from(type_id)) else {
                return StatusCode::ScriptNotFound;
            };
            if entry.slot().gc_handle == 0 {
                return StatusCode::ScriptNotFound;
            }
            if entry.attachment_identity() != attachment_identity {
                return StatusCode::InvalidHandle;
            }
            let slot = entry.fixed_fields_slot();
            // SAFETY: each output was rejected above when null, and the `# Safety`
            // contract makes every non-null value point to writable storage of its type.
            unsafe {
                *out_page = slot.page;
                *out_word_offset = slot.word_offset;
                *out_len = slot.len;
                *out_generation = slot.generation;
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Record fixed fields that managed code wrote in place in the mutation journal.
///
/// `words` is a flat array of `word_count` `u64` words containing whole
/// 5-word records: entity bits, script type ID, layout ID, attachment identity,
/// and field ID. Records whose attachment is gone or was replaced are skipped.
/// A malformed record or non-multiple word count rejects the whole call before
/// anything is recorded.
///
/// # Safety
///
/// `words` must be null with `word_count == 0`, or point to `word_count`
/// readable `u64` words.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_fields_publish(words: *const u64, word_count: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if word_count == 0 {
            return StatusCode::Ok;
        }
        let word_len = word_count as usize;
        if !word_len.is_multiple_of(FIXED_FIELD_PUBLISH_RECORD_WORDS) {
            set_last_error("publish words must be non-null and a whole number of 5-word records");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: the `# Safety` contract guarantees `words` points to `word_count` readable,
        // aligned `u64` words untouched for this call.
        let Ok(words) = (unsafe { acacia_scripting_core::abi::slice(words, word_count) }) else {
            set_last_error("publish words must be non-null and a whole number of 5-word records");
            return StatusCode::InvalidArgument;
        };
        let mut mutations = Vec::with_capacity(word_len / FIXED_FIELD_PUBLISH_RECORD_WORDS);
        for &[entity_bits, script_type_id, layout_id, attachment_identity, field_id] in
            words.as_chunks::<FIXED_FIELD_PUBLISH_RECORD_WORDS>().0
        {
            let Ok(owner) = OwnerKey::script(entity_bits, script_type_id, layout_id, attachment_identity) else {
                set_last_error("publish record names an invalid script owner");
                return StatusCode::InvalidArgument;
            };
            let Some(field_id) = u32::try_from(field_id).ok().filter(|id| *id != 0) else {
                set_last_error("publish record field ID must be a non-zero u32");
                return StatusCode::InvalidArgument;
            };
            mutations.push((owner, field_id));
        }
        write_world(|world| {
            mutations.retain(|(owner, _)| owner_is_live(world, owner));
            for (owner, field_id) in mutations {
                super::packet::publish_field_mutations(world, owner, [field_id]);
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

fn owner_is_live(world: &acacia_ecs::World, owner: &OwnerKey) -> bool {
    let entity = acacia_core::Entity::from(FfiEntity(owner.entity_bits));
    if !world.is_alive(entity) {
        return false;
    }
    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return false;
    };
    store
        .get(entity, ScriptTypeId::from_raw_unchecked(owner.concrete_type_id))
        .is_some_and(|entry| entry.slot().gc_handle != 0 && entry.attachment_identity() == owner.table_owner_id)
}
