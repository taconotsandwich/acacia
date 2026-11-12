use std::path::Path;

use libloading::{Library, Symbol};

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
        // SAFETY: `Library::new` runs the library's initializers, which is only sound for a trusted
        // library; this function's own `# Safety` section passes exactly that requirement (loading
        // is safe for this process) on to its caller, and `path` is only borrowed for the call.
        let library = unsafe { Library::new(path) }?;
        Ok(Self { library })
    }

    /// Resolve a symbol from the loaded library.
    ///
    /// # Safety
    /// The requested type must match the actual exported symbol.
    pub unsafe fn symbol<T>(&self, symbol: &[u8]) -> Result<Symbol<'_, T>, libloading::Error> {
        // SAFETY: `Library::get` requires that `T` match the exported symbol's real type, which is
        // this function's own `# Safety` requirement on its caller; the returned `Symbol` borrows
        // `self.library`, so it cannot outlive the loaded image.
        unsafe { self.library.get(symbol) }
    }

    /// Resolve a copyable function pointer or value symbol.
    ///
    /// The copy is not tied to `self` by a lifetime, unlike [`symbol`](Self::symbol).
    ///
    /// # Safety
    /// The requested type must match the actual exported symbol. The value, and
    /// any pointer it holds, is valid only while this library stays loaded: a
    /// call through it after `self` is dropped is undefined behavior.
    pub unsafe fn symbol_value<T: Copy>(&self, symbol: &[u8]) -> Result<T, libloading::Error> {
        // SAFETY: `symbol` carries the same requirement as this function, that `T` match the
        // exported symbol; dereferencing the `Symbol` copies a `T` out of the image while `self`
        // still holds the library, so the read happens on mapped memory.
        Ok(*unsafe { self.symbol(symbol) }?)
    }
}
