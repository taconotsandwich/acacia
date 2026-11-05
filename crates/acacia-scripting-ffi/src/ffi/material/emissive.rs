use super::pbr::{read_slot, slot_word_count, write_slot};
use super::*;

fn finish(status: Option<Option<StatusCode>>) -> StatusCode {
    match status {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
/// `words` must point to `word_count` writable, aligned u32 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_get_pbr_slot(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    words: *mut u32,
    word_count: usize,
) -> StatusCode {
    if words.is_null() || slot_word_count(slot, false) != Some(word_count) {
        set_last_error("invalid PBR slot or output word count");
        return StatusCode::InvalidArgument;
    }
    finish(read_resource_optional::<MaterialStore, _>(|store| {
        let Some(mat) = store.get::<PbrMaterial>(material_id_from_halves(id_lo, id_hi)) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        read_slot(mat, slot, unsafe {
            std::slice::from_raw_parts_mut(words, word_count)
        });
        StatusCode::Ok
    }))
}

/// # Safety
/// `words` must point to `word_count` readable, aligned u32 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_set_pbr_slot(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    words: *const u32,
    word_count: usize,
) -> StatusCode {
    if words.is_null() || slot_word_count(slot, true) != Some(word_count) {
        set_last_error("invalid or read-only PBR slot or input word count");
        return StatusCode::InvalidArgument;
    }
    finish(write_resource_optional::<MaterialStore, _>(|store| {
        let Some(mat) = store.get_mut::<PbrMaterial>(material_id_from_halves(id_lo, id_hi)) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        let mut candidate = mat.clone();
        if !write_slot(&mut candidate, slot, unsafe {
            std::slice::from_raw_parts(words, word_count)
        }) {
            set_last_error("invalid PBR slot value");
            return StatusCode::InvalidArgument;
        }
        if let Err(error) = candidate.validate_subsurface() {
            set_last_error(error);
            return StatusCode::InvalidArgument;
        }
        *mat = candidate;
        StatusCode::Ok
    }))
}
