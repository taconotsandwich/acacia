use super::*;

pub(crate) fn register_named_type(type_id: FfiScriptTypeId, name: &str) -> StatusCode {
    unsafe {
        acacia_script_register_type(
            type_id,
            TEST_LAYOUT_FINGERPRINT,
            name.as_ptr(),
            name.len() as i32,
            0xFF,
        )
    }
}

/// Drive the two-call contract exactly as the managed `ScriptLookup` does: probe
/// the count with a null buffer, then fill an exact-sized buffer. Returns the
/// fill call's status and the handles actually written.
pub(crate) fn collect_handles(entity: FfiEntity) -> (StatusCode, Vec<u64>) {
    let mut count = 0i32;
    let status =
        unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
    if status != StatusCode::Ok || count <= 0 {
        return (status, Vec::new());
    }
    let mut buf = vec![0u64; count as usize];
    let mut filled = 0i32;
    let fill_status = unsafe {
        acacia_script_collect_handles(entity, buf.as_mut_ptr(), buf.len() as i32, &mut filled)
    };
    buf.truncate(filled.max(0) as usize);
    (fill_status, buf)
}
