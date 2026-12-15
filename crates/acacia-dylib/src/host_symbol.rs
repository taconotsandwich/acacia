use core::{fmt, mem};

/// Error returned when resolving a symbol from the process's main program image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostSymbolError {
    MissingNulTerminator,
    InteriorNul,
    InvalidTypeSize { actual: usize, expected: usize },
    MainImageUnavailable,
    UnsupportedPlatform,
}

impl fmt::Display for HostSymbolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingNulTerminator => f.write_str("host symbol name must be NUL-terminated"),
            Self::InteriorNul => f.write_str("host symbol name contains an interior NUL"),
            Self::InvalidTypeSize { actual, expected } => {
                write!(
                    f,
                    "host symbol type must have pointer size (got {actual} bytes, expected {expected})"
                )
            }
            Self::MainImageUnavailable => f.write_str("failed to open the main program image"),
            Self::UnsupportedPlatform => f.write_str("host symbol lookup is unavailable on this platform"),
        }
    }
}

impl core::error::Error for HostSymbolError {}

/// Resolve an optional copyable symbol from the process's main image.
///
/// This feature contains no filesystem loader or plugin registry. It exists
/// only for an embedded release host to reach its retained plugin symbols.
///
/// The lookup is `dlsym` with `RTLD_DEFAULT` on macOS and iOS, `dlsym(NULL)`
/// on other unix, and `GetProcAddress(GetModuleHandleW(NULL))` on Windows.
/// `libloading::Library::this()` is not a substitute: its `dlopen(NULL)`
/// handle searches only the main image and its dependencies on macOS.
///
/// # Safety
///
/// The caller asserts that the symbol's real type is `T`: a function symbol's
/// exact `extern` signature, or a data symbol's pointer type. The size check
/// below only rejects non-pointer-sized `T`; it cannot see a wrong signature,
/// and calling or reading through a mistyped `T` is undefined behavior.
pub unsafe fn main_program_symbol_value<T: Copy>(symbol: &[u8]) -> Result<Option<T>, HostSymbolError> {
    if symbol.last() != Some(&0) {
        return Err(HostSymbolError::MissingNulTerminator);
    }
    if symbol[..symbol.len() - 1].contains(&0) {
        return Err(HostSymbolError::InteriorNul);
    }
    let expected = mem::size_of::<*mut core::ffi::c_void>();
    let actual = mem::size_of::<T>();
    if actual != expected {
        return Err(HostSymbolError::InvalidTypeSize { actual, expected });
    }

    #[cfg(unix)]
    {
        #[cfg_attr(any(target_os = "linux", target_os = "android"), link(name = "dl"))]
        unsafe extern "C" {
            fn dlsym(handle: *mut core::ffi::c_void, symbol: *const core::ffi::c_char) -> *mut core::ffi::c_void;
        }

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let main_program = (-2_isize) as *mut core::ffi::c_void;
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let main_program = core::ptr::null_mut();

        // SAFETY: symbol is NUL-terminated with no interior NUL (checked
        // above), and main_program is RTLD_DEFAULT or NULL, both valid dlsym
        // handles for the main program's search.
        let address = unsafe { dlsym(main_program, symbol.as_ptr().cast()) };
        if address.is_null() {
            return Ok(None);
        }
        // SAFETY: the one forced data-to-function pointer conversion: Rust has
        // no cast from `*mut c_void` to a function pointer. T is pointer-sized
        // (checked above), so transmute_copy reads exactly the address bytes,
        // and the caller asserts the symbol's real type is T.
        Ok(Some(unsafe { mem::transmute_copy(&address) }))
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleW(name: *const u16) -> *mut core::ffi::c_void;
            fn GetProcAddress(module: *mut core::ffi::c_void, symbol: *const u8) -> *mut core::ffi::c_void;
        }

        // SAFETY: a null module name asks for the calling process's own
        // image handle, which needs no release.
        let module = unsafe { GetModuleHandleW(core::ptr::null()) };
        if module.is_null() {
            return Err(HostSymbolError::MainImageUnavailable);
        }
        // SAFETY: module is the live main-image handle, and symbol is
        // NUL-terminated with no interior NUL (checked above).
        let address = unsafe { GetProcAddress(module, symbol.as_ptr()) };
        if address.is_null() {
            return Ok(None);
        }
        // SAFETY: the one forced data-to-function pointer conversion: Rust has
        // no cast from `*mut c_void` to a function pointer. T is pointer-sized
        // (checked above), so transmute_copy reads exactly the address bytes,
        // and the caller asserts the symbol's real type is T.
        Ok(Some(unsafe { mem::transmute_copy(&address) }))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = symbol;
        Err(HostSymbolError::UnsupportedPlatform)
    }
}

#[cfg(test)]
#[path = "tests/host_symbol/mod.rs"]
mod tests;
