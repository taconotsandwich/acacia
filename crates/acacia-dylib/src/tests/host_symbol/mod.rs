use super::{HostSymbolError, main_program_symbol_value};

#[test]
fn absent_symbol_is_none() {
    // SAFETY: the symbol does not exist, so no value of the asserted
    // `extern "C" fn()` type is produced.
    let found = unsafe { main_program_symbol_value::<extern "C" fn()>(b"acacia_absent_symbol_zzz\0") };
    assert!(matches!(found, Ok(None)));
}

#[test]
fn malformed_symbol_is_rejected() {
    // SAFETY: the malformed name is rejected before any lookup, so no value of
    // the asserted `extern "C" fn()` type is produced.
    let found = unsafe { main_program_symbol_value::<extern "C" fn()>(b"bad\0symbol\0") };
    assert_eq!(found.unwrap_err(), HostSymbolError::InteriorNul);
}

#[cfg(unix)]
#[test]
fn resolves_a_process_symbol() {
    // SAFETY: libc's malloc has the C signature
    // `unsafe extern "C" fn(usize) -> *mut c_void`, and the test never calls it.
    let found =
        unsafe { main_program_symbol_value::<unsafe extern "C" fn(usize) -> *mut core::ffi::c_void>(b"malloc\0") };
    assert!(matches!(found, Ok(Some(_))));
}
