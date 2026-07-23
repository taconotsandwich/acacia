/// Resolve an optional copyable symbol from the process's main image.
///
/// This feature contains no filesystem loader or plugin registry. It exists
/// only for an embedded release host to reach its retained plugin symbols.
///
/// # Safety
/// `T` must match the exported symbol's actual type.
pub unsafe fn main_program_symbol_value<T: Copy>(symbol: &[u8]) -> Result<Option<T>, String> {
    if symbol.last() != Some(&0) {
        return Err("host symbol name must be NUL-terminated".to_string());
    }
    if symbol[..symbol.len() - 1].contains(&0) {
        return Err("host symbol name contains an interior NUL".to_string());
    }
    if std::mem::size_of::<T>() != std::mem::size_of::<*mut core::ffi::c_void>() {
        return Err("host symbol type must have pointer size".to_string());
    }

    #[cfg(unix)]
    {
        #[cfg_attr(any(target_os = "linux", target_os = "android"), link(name = "dl"))]
        unsafe extern "C" {
            fn dlsym(
                handle: *mut core::ffi::c_void,
                symbol: *const core::ffi::c_char,
            ) -> *mut core::ffi::c_void;
        }

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let main_program = (-2_isize) as *mut core::ffi::c_void;
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let main_program = std::ptr::null_mut();

        let address = unsafe { dlsym(main_program, symbol.as_ptr().cast()) };
        if address.is_null() {
            return Ok(None);
        }
        return Ok(Some(unsafe { std::mem::transmute_copy(&address) }));
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleW(name: *const u16) -> *mut core::ffi::c_void;
            fn GetProcAddress(
                module: *mut core::ffi::c_void,
                symbol: *const u8,
            ) -> *mut core::ffi::c_void;
        }

        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        if module.is_null() {
            return Err("failed to open the main program image".to_string());
        }
        let address = unsafe { GetProcAddress(module, symbol.as_ptr()) };
        if address.is_null() {
            return Ok(None);
        }
        return Ok(Some(unsafe { std::mem::transmute_copy(&address) }));
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = symbol;
        Err("host symbol lookup is unavailable on this platform".to_string())
    }
}

#[cfg(test)]
mod tests {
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
}
