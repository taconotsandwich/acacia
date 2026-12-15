use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::script_quarantine::ScriptQuarantine;

/// Number of script types the last registration commit refused to register.
///
/// A world with nothing quarantined reports 0, which is also what a world
/// without the resource reports: the two are the same fact. Returns -1 if no
/// world pointer is installed on this thread.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_quarantine_count() -> i32 {
    acacia_scripting_core::abi::guard(
        || match read_resource_optional::<ScriptQuarantine, _>(ScriptQuarantine::len) {
            Some(count) => count.unwrap_or(0) as i32,
            None => {
                set_last_error("no world pointer set");
                -1
            }
        },
    )
}

/// Copy the name of the quarantined script at `index`, in the script-name order
/// [`acacia_script_quarantine_count`] counts.
///
/// Returns the number of UTF-8 bytes written on success, or 0 if `index` is out
/// of range. If `out_buf` is null or too small, returns the negated required
/// byte length so the caller can size a buffer and call again. Returns
/// [`i32::MIN`] if no world pointer is installed on this thread.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_quarantine_get_name(index: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if index < 0 || buf_len < 0 {
            return 0;
        }
        let written = read_resource_optional::<ScriptQuarantine, _>(|quarantine| {
            let Some((name, _)) = quarantine.iter().nth(index as usize) else {
                return 0;
            };
            let bytes = name.as_bytes();
            if out_buf.is_null() || (buf_len as usize) < bytes.len() {
                return -(bytes.len() as i32);
            }
            // SAFETY: out_buf was verified non-null with room for bytes.len().
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
            }
            bytes.len() as i32
        });
        match written {
            Some(written) => written.unwrap_or(0),
            None => {
                set_last_error("no world pointer set");
                i32::MIN
            }
        }
    })
}
