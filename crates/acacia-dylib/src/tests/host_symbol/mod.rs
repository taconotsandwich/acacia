use super::main_program_symbol_value;

#[test]
fn absent_symbol_is_none() {
    let found =
        unsafe { main_program_symbol_value::<extern "C" fn()>(b"acacia_absent_symbol_zzz\0") };
    assert!(matches!(found, Ok(None)));
}

#[test]
fn malformed_symbol_is_rejected() {
    let found = unsafe { main_program_symbol_value::<extern "C" fn()>(b"bad\0symbol\0") };
    assert!(found.is_err());
}

#[cfg(unix)]
#[test]
fn resolves_a_process_symbol() {
    let found = unsafe {
        main_program_symbol_value::<unsafe extern "C" fn(usize) -> *mut core::ffi::c_void>(
            b"malloc\0",
        )
    };
    assert!(matches!(found, Ok(Some(_))));
}
