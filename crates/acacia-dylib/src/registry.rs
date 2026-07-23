use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(feature = "hot-reload")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::abi::LibMeta;
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;
use crate::loader;
#[cfg(feature = "native-importer")]
use crate::native_importer::{self, LoadedNativeImporter};

#[cfg(feature = "hot-reload")]
static RELOAD_COPY_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct LoadedLibrary {
    // Keep the library handle alive for exported symbols and metadata.
    library: Option<DynamicLibrary>,
    exports: Vec<String>,
    meta: LibMeta,
    path: PathBuf,
    #[cfg(feature = "hot-reload")]
    shadow_path: Option<PathBuf>,
}

impl LoadedLibrary {
    #[cfg(feature = "hot-reload")]
    fn cleanup_shadow(&mut self) {
        drop(self.library.take());
        if let Some(path) = self.shadow_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    pub fn metadata(&self) -> &LibMeta {
        &self.meta
    }

    #[cfg(feature = "native-importer")]
    pub fn native_importers(
        self: &Arc<Self>,
    ) -> Result<Option<Vec<LoadedNativeImporter>>, DylibError> {
        native_importer::load_native_importers(Arc::clone(self))
    }

    /// Resolve an optional copyable function pointer or value from this
    /// library.
    ///
    /// # Safety
    /// `T` must match the actual symbol type. Values remain valid while this
    /// shared library handle is alive.
    pub(crate) unsafe fn symbol_value<T: Copy>(
        &self,
        symbol: &[u8],
    ) -> Result<Option<T>, DylibError> {
        let Some(library) = self.library.as_ref() else {
            return Ok(None);
        };
        match unsafe { library.symbol_value::<T>(symbol) } {
            Ok(value) => Ok(Some(value)),
            Err(
                libloading::Error::DlSym { .. }
                | libloading::Error::DlSymUnknown
                | libloading::Error::GetProcAddress { .. }
                | libloading::Error::GetProcAddressUnknown,
            ) => Ok(None),
            Err(source) => Err(DylibError::SymbolLookupFailed {
                library: self.path.display().to_string(),
                symbol: String::from_utf8_lossy(symbol)
                    .trim_end_matches('\0')
                    .to_string(),
                source,
            }),
        }
    }
}

#[cfg(feature = "hot-reload")]
impl Drop for LoadedLibrary {
    fn drop(&mut self) {
        self.cleanup_shadow();
    }
}

/// Manages the lifecycle of loaded native plugin libraries.
pub struct FunctionRegistry {
    libraries: HashMap<String, Arc<LoadedLibrary>>,
}

impl FunctionRegistry {
    pub fn new() -> Self {
        Self {
            libraries: HashMap::new(),
        }
    }

    /// Load and register a native plugin, returning a shared handle that keeps
    /// all resolved code and static manifest data resident.
    pub fn load(&mut self, path: &Path) -> Result<Arc<LoadedLibrary>, DylibError> {
        let (library, meta, exports) = loader::load_library(path)?;

        if self.libraries.contains_key(&meta.name) {
            return Err(DylibError::DuplicateName {
                name: meta.name.clone(),
            });
        }

        let name = meta.name.clone();
        let loaded = Arc::new(LoadedLibrary {
            library: Some(library),
            exports,
            meta,
            path: path.to_path_buf(),
            #[cfg(feature = "hot-reload")]
            shadow_path: None,
        });
        self.libraries.insert(name.clone(), Arc::clone(&loaded));

        Ok(loaded)
    }

    /// Unload a previously loaded library.
    pub fn unload(&mut self, name: &str) -> Result<(), DylibError> {
        if self.libraries.remove(name).is_none() {
            return Err(DylibError::NotLoaded {
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Detach `name` from the registry while **leaking** its OS library handle,
    /// so the mapped code stays resident for the process lifetime and is never
    /// `dlclose`d. Returns `true` if the library was present.
    ///
    /// This exists for hosts that must keep a library's code alive *after* the
    /// registry (or the [`App`](../../acacia_app/struct.App.html) owning it) is
    /// torn down. The motivating case is a native plugin that carries Rust
    /// script thunks: the script host's registry and every attached script blob
    /// column hold raw thunk pointers *into* the library, so unloading it would
    /// dangle them all. When such a plugin rides a per-session `App` that the
    /// editor drops on Stop, calling this once (right after the scripts are
    /// wired) removes the library from the registry so the session teardown can
    /// never close it. The shared handle and any shadow copy on disk are
    /// intentionally leaked, mirroring the "old images are left resident"
    /// stance used for hot-reload.
    pub fn leak_library(&mut self, name: &str) -> bool {
        match self.libraries.remove(name) {
            Some(loaded) => {
                // Forget the registry's shared handle so the loaded library
                // retains one permanent strong reference. Other holders may
                // release their references without unmapping its code.
                std::mem::forget(loaded);
                true
            }
            None => false,
        }
    }

    /// Reload a library by validating a new handle and then swapping it in.
    ///
    /// The library must already be loaded under `name`. If loading or
    /// validation fails, the previous library remains registered.
    #[cfg(feature = "hot-reload")]
    pub fn reload(&mut self, name: &str, path: &Path) -> Result<&LibMeta, DylibError> {
        if !self.libraries.contains_key(name) {
            return Err(DylibError::NotLoaded {
                name: name.to_owned(),
            });
        }

        let load_path = shadow_copy_for_reload(path)?;
        let (library, meta, exports) = match loader::load_library(&load_path) {
            Ok(loaded) => loaded,
            Err(err) => {
                let _ = std::fs::remove_file(&load_path);
                return Err(err);
            }
        };
        if meta.name != name {
            drop(library);
            let _ = std::fs::remove_file(&load_path);
            return Err(DylibError::ReloadNameMismatch {
                expected: name.to_owned(),
                got: meta.name,
            });
        }

        let loaded_name = name.to_owned();
        let replacement = Arc::new(LoadedLibrary {
            library: Some(library),
            exports,
            meta,
            path: path.to_path_buf(),
            shadow_path: Some(load_path),
        });
        self.libraries.insert(loaded_name.clone(), replacement);

        Ok(&self.libraries[&loaded_name].meta)
    }

    /// Iterate over all loaded libraries' metadata.
    pub fn loaded_libraries(&self) -> impl Iterator<Item = &LibMeta> {
        self.libraries.values().map(|l| &l.meta)
    }

    /// Get the export names for a loaded library.
    pub fn exports(&self, name: &str) -> Result<&[String], DylibError> {
        self.libraries
            .get(name)
            .map(|l| l.exports.as_slice())
            .ok_or_else(|| DylibError::NotLoaded {
                name: name.to_owned(),
            })
    }

    /// Get the path a library was loaded from.
    pub fn library_path(&self, name: &str) -> Result<&Path, DylibError> {
        self.libraries
            .get(name)
            .map(|l| l.path.as_path())
            .ok_or_else(|| DylibError::NotLoaded {
                name: name.to_owned(),
            })
    }

    /// Check if a library is loaded.
    pub fn is_loaded(&self, name: &str) -> bool {
        self.libraries.contains_key(name)
    }

    /// Resolve an optional `Copy` symbol (a function pointer or plain value)
    /// from a loaded library by name.
    ///
    /// This is how a caller probes a plugin for a *secondary*, optional ABI it
    /// may or may not carry - e.g. the native Rust-script manifest symbol
    /// `_acacia_scripts`, which a plain plugin does not export. A missing
    /// symbol is therefore not an error: it returns `Ok(None)`. `Ok(Some(_))`
    /// means the symbol resolved; `Err(NotLoaded)` means the library name
    /// itself is unknown to the registry.
    ///
    /// # Safety
    /// `T` must match the actual type of the exported symbol. Any pointer the
    /// symbol yields (or that `T` transitively references) stays valid only
    /// while this library remains loaded; unloading or reloading it invalidates
    /// every such pointer.
    pub unsafe fn symbol_value<T: Copy>(
        &self,
        name: &str,
        symbol: &[u8],
    ) -> Result<Option<T>, DylibError> {
        let loaded = self
            .libraries
            .get(name)
            .ok_or_else(|| DylibError::NotLoaded {
                name: name.to_owned(),
            })?;
        unsafe { loaded.symbol_value::<T>(symbol) }
    }
}

#[cfg(feature = "hot-reload")]
fn shadow_copy_for_reload(path: &Path) -> Result<PathBuf, DylibError> {
    let counter = RELOAD_COPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("plugin");
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("dylib");
    let shadow_name = format!("{stem}.acacia-reload-{pid}-{counter}.{extension}");
    let shadow_path = directory.join(shadow_name);
    std::fs::copy(path, &shadow_path).map_err(|source| DylibError::Io {
        path: shadow_path.clone(),
        source,
    })?;
    Ok(shadow_path)
}

impl Default for FunctionRegistry {
    fn default() -> Self {
        Self::new()
    }
}
