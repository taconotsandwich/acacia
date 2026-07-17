use std::path::Path;

use libloading::{Library, Symbol};

use crate::error::DylibError;

/// Loaded dynamic library handle with shared symbol lookup helpers.
pub struct DynamicLibrary {
    library: Library,
}

impl DynamicLibrary {
    /// Load a dynamic library from a filesystem path or platform loader name.
    ///
    /// # Safety
    /// The caller must ensure that loading the library is safe for the current
    /// process and that any resolved symbols are used with the correct type.
    pub unsafe fn load(path: &Path) -> Result<Self, libloading::Error> {
        let library = unsafe { Library::new(path) }?;
        Ok(Self { library })
    }

    /// Resolve a symbol from the loaded library.
    ///
    /// # Safety
    /// The requested type must match the actual exported symbol.
    pub unsafe fn symbol<T>(&self, symbol: &[u8]) -> Result<Symbol<'_, T>, libloading::Error> {
        unsafe { self.library.get(symbol) }
    }

    /// Resolve a copyable function pointer or value symbol.
    ///
    /// # Safety
    /// The requested type must match the actual exported symbol.
    pub unsafe fn symbol_value<T: Copy>(&self, symbol: &[u8]) -> Result<T, libloading::Error> {
        Ok(*unsafe { self.symbol(symbol) }?)
    }
}

/// Resolve an optional `Copy` symbol (a function pointer or plain value) from the
/// host process's own image - the "main program".
///
/// A release/dist build force-links exactly one native plugin's objects straight
/// into the host executable instead of shipping a dylib, so that plugin's
/// `#[no_mangle]` exports live in this process image and never appear in a
/// [`FunctionRegistry`](crate::FunctionRegistry). This looks such a symbol up in
/// the running program the same way the managed `@main` resolver does
/// (`NativeLibrary.GetMainProgramHandle()`), so a probe for a static plugin's
/// optional payload - e.g. the Rust-script manifest symbol `_acacia_scripts_v1` -
/// mirrors [`FunctionRegistry::symbol_value`](crate::FunctionRegistry::symbol_value)
/// for a dylib's.
///
/// A missing symbol is `Ok(None)` (the probe is optional by contract, exactly
/// like `symbol_value`); only a platform failure to obtain the main-program
/// handle is `Err`.
///
/// # Safety
/// `T` must match the actual type of the exported symbol. Any pointer the symbol
/// yields (or that `T` transitively references) is valid for the process
/// lifetime: the main program image is never unloaded.
pub unsafe fn main_program_symbol_value<T: Copy>(symbol: &[u8]) -> Result<Option<T>, DylibError> {
    #[cfg(unix)]
    {
        // `dlopen(NULL, ...)`: a handle whose symbol lookups search the running
        // program image (and everything loaded into it); it loads nothing new.
        let library = libloading::os::unix::Library::this();
        // SAFETY: `T` must match the symbol's real type (forwarded to the caller).
        // A dlsym miss maps to `None`; the probe is optional by contract. The
        // resolved value is `Copy`d out before `library` drops, and the code it
        // points at lives in the never-unloaded main image, so it outlives `library`.
        match unsafe { library.get::<T>(symbol) } {
            Ok(sym) => Ok(Some(*sym)),
            Err(_) => Ok(None),
        }
    }
    #[cfg(windows)]
    {
        // `GetModuleHandleExW(0, NULL, _)`: a handle to the host executable image.
        let library =
            libloading::os::windows::Library::this().map_err(|source| DylibError::LoadFailed {
                path: std::path::PathBuf::from("@main"),
                source,
            })?;
        // SAFETY: as the unix arm above.
        match unsafe { library.get::<T>(symbol) } {
            Ok(sym) => Ok(Some(*sym)),
            Err(_) => Ok(None),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        // No native-plugin platform: there is no host image to probe.
        let _ = symbol;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::main_program_symbol_value;

    #[test]
    fn main_program_probe_returns_none_for_an_absent_symbol() {
        // A symbol certain not to exist in any image: an optional probe miss is
        // `Ok(None)`, never an error (mirrors `FunctionRegistry::symbol_value`).
        let found = unsafe {
            main_program_symbol_value::<extern "C" fn()>(b"acacia_definitely_absent_symbol_zzz\0")
        };
        assert!(
            matches!(found, Ok(None)),
            "an absent host-image symbol must probe to Ok(None), got {found:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn main_program_probe_resolves_a_globally_visible_symbol() {
        // `malloc` is a libc symbol loaded into every process image at startup, so
        // the host-image probe (dlopen(NULL) + dlsym) resolves it - proving the
        // helper reaches symbols living in the running program, which is exactly how
        // a force-linked static plugin's `_acacia_scripts_v1` is reached.
        let malloc = unsafe {
            main_program_symbol_value::<unsafe extern "C" fn(usize) -> *mut core::ffi::c_void>(
                b"malloc\0",
            )
        };
        assert!(
            matches!(malloc, Ok(Some(_))),
            "the host image probe must resolve the globally visible `malloc`"
        );
    }
}
