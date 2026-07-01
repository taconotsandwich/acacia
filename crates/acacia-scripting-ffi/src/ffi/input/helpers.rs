use acacia_input::{ControlId, InputResource};

/// # Safety
/// `ptr` must point to valid UTF-8 bytes of length `len`, or be null.
pub(super) unsafe fn decode_str<'a>(ptr: *const u8, len: i32) -> Option<&'a str> {
    if ptr.is_null() || len < 0 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).ok()
}

pub(super) fn control_id_for(input: &InputResource, path: &str) -> Option<ControlId> {
    input.interner.lookup(path).map(ControlId)
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
pub(super) unsafe fn write_str_to_buffer(value: &str, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    let bytes = value.as_bytes();
    let required = bytes.len() as i32;
    if out_ptr.is_null() || out_capacity == 0 {
        return required;
    }
    let to_write = (required as usize).min(out_capacity as usize);
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, to_write) };
    required
}
