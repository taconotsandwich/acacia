//! Managed access to the blobs that hold script fixed-size fields.
//!
//! Managed scripts read and write their fixed fields in place, at the blob
//! address these exports hand out. They keep an address with the blob
//! generation read alongside it, and look it up again once the generation
//! moves. Writes made in place reach the mutation journal through
//! [`acacia_script_fixed_fields_publish`], without a packet round trip and
//! without advancing the storage epoch.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::fixed_field_blob::{
    current_fixed_field_blob_generation, fixed_field_blob_generation,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ManagedScriptStore, StatusCode};

/// `u64` words in one [`acacia_script_fixed_fields_publish`] record: entity
/// bits, script type ID, layout ID, attachment identity, field ID.
pub const FIXED_FIELD_PUBLISH_RECORD_WORDS: usize = 5;

/// Write the address of the process-wide fixed-field blob generation.
///
/// The generation is a `u64` that advances whenever a non-empty blob is freed.
/// The address stays valid for the life of the process.
///
/// # Safety
///
/// `out_address` must be null or point to a writable `u64`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_blob_generation_address(
    out_address: *mut u64,
) -> StatusCode {
    if out_address.is_null() {
        set_last_error("generation address output must be valid");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: `out_address` was rejected above when null, and the `# Safety`
    // contract makes any other value point to a writable `u64`.
    unsafe { *out_address = fixed_field_blob_generation().as_ptr() as u64 };
    StatusCode::Ok
}

/// Look up the fixed-field blob of one exact managed attachment.
///
/// On success writes the blob address, its length in bytes and the blob
/// generation current at the lookup. The address stays valid until the
/// generation moves.
///
/// # Safety
///
/// `out_address`, `out_len` and `out_generation` must each be null or point to
/// writable storage of their type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_blob_lookup(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    out_address: *mut u64,
    out_len: *mut u32,
    out_generation: *mut u64,
) -> StatusCode {
    if out_address.is_null()
        || out_len.is_null()
        || out_generation.is_null()
        || attachment_identity == 0
    {
        set_last_error("blob outputs and attachment identity must be valid");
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
        let Ok(len) = u32::try_from(entry.fixed_fields().len()) else {
            set_last_error("fixed-field blob exceeds the FFI size range");
            return StatusCode::InternalError;
        };
        // SAFETY: each output was rejected above when null, and the `# Safety`
        // contract makes any other value point to writable storage of its type.
        unsafe {
            *out_address = entry.fixed_fields_address() as u64;
            *out_len = len;
            *out_generation = current_fixed_field_blob_generation();
        }
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Record fixed fields that managed code wrote in place in the mutation journal.
///
/// Each record is [`FIXED_FIELD_PUBLISH_RECORD_WORDS`] `u64` words: entity bits,
/// script type ID, layout ID, attachment identity and field ID. Records whose
/// attachment is gone or was replaced are skipped, since their writes landed in
/// a blob no live script owns. A malformed record rejects the whole call before
/// anything is recorded.
///
/// # Safety
///
/// `records` must be null with `record_count == 0`, or point to
/// `record_count * FIXED_FIELD_PUBLISH_RECORD_WORDS` readable `u64` words.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_fixed_fields_publish(
    records: *const u64,
    record_count: u32,
) -> StatusCode {
    if record_count == 0 {
        return StatusCode::Ok;
    }
    if records.is_null() {
        set_last_error("publish records must be valid");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: `records` is non-null, and the `# Safety` contract makes it point to
    // `record_count` whole records that stay untouched for this call. A record is
    // an array of `u64`, so it has the alignment of the words it is read from.
    let records = unsafe {
        std::slice::from_raw_parts(
            records.cast::<[u64; FIXED_FIELD_PUBLISH_RECORD_WORDS]>(),
            record_count as usize,
        )
    };
    let mut mutations = Vec::with_capacity(records.len());
    for &[
        entity_bits,
        script_type_id,
        layout_id,
        attachment_identity,
        field_id,
    ] in records
    {
        let Ok(owner) =
            OwnerKey::script(entity_bits, script_type_id, layout_id, attachment_identity)
        else {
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
        .get(entity, ScriptTypeId(owner.concrete_type_id))
        .is_some_and(|entry| {
            entry.slot().gc_handle != 0 && entry.attachment_identity() == owner.table_owner_id
        })
}
