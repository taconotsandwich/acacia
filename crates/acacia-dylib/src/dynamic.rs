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
