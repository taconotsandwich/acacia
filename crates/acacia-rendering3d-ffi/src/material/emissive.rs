use acacia_scripting_core::abi::{out_slice, slice};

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
///
/// `words` points to `word_count` writable `u32` slots, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_get_pbr_slot(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    words: *mut u32,
    word_count: usize,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `words` as `word_count` writable u32 slots.
        let out = match unsafe { out_slice(words, word_count) } {
            Ok(out) => out,
            Err(err) => return report("words", err),
        };
        if slot_word_count(slot, false) != Some(out.len()) {
            set_last_error("invalid PBR slot or output word count");
            return StatusCode::InvalidArgument;
        }
        finish(read_resource_optional::<MaterialStore, _>(|store| {
            let Some(mat) = store.get::<PbrMaterial>(material_id_from_halves(id_lo, id_hi)) else {
                set_last_error("PBR material not found in store");
                return StatusCode::InternalError;
            };
            let mut slot_words = vec![0; out.len()];
            read_slot(mat, slot, &mut slot_words);
            out.write_copy_of_slice(&slot_words);
            StatusCode::Ok
        }))
    })
}

/// # Safety
///
/// `words` points to `word_count` readable `u32` values, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_set_pbr_slot(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    words: *const u32,
    word_count: usize,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `words` as `word_count` readable u32 values.
        let words = match unsafe { slice(words, word_count) } {
            Ok(words) => words,
            Err(err) => return report("words", err),
        };
        if slot_word_count(slot, true) != Some(words.len()) {
            set_last_error("invalid or read-only PBR slot or input word count");
            return StatusCode::InvalidArgument;
        }
        finish(write_resource_optional::<MaterialStore, _>(|store| {
            let Some(mat) = store.get_mut::<PbrMaterial>(material_id_from_halves(id_lo, id_hi)) else {
                set_last_error("PBR material not found in store");
                return StatusCode::InternalError;
            };
            let mut candidate = mat.clone();
            if !write_slot(&mut candidate, slot, words) {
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
    })
}
