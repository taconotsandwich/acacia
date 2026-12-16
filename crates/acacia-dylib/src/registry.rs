use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(feature = "native-importer")]
use acacia_asset::{Sha256Digest, hash_file};

use crate::abi::LibMeta;
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;
use crate::loader;
#[cfg(feature = "native-importer")]
use crate::native_importer::{self, LoadedNativeImporter};

static RELOAD_COPY_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "native-importer")]
struct LibrarySnapshot {
    _directory: tempfile::TempDir,
    path: PathBuf,
}

#[cfg(feature = "native-importer")]
impl LibrarySnapshot {
    fn create(source_path: &Path) -> Result<Self, DylibError> {
        let directory = tempfile::Builder::new()
            .prefix("acacia-dylib-")
            .tempdir()
            .map_err(|source| DylibError::IO {
                path: std::env::temp_dir(),
                source,
            })?;
        let file_name = source_path.file_name().ok_or_else(|| DylibError::IO {
            path: source_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "dynamic library path must name a file",
            ),
        })?;
        let path = directory.path().join(file_name);
        std::fs::copy(source_path, &path).map_err(|source| DylibError::IO {
            path: source_path.to_path_buf(),
            source,
        })?;
        Ok(Self {
            _directory: directory,
            path,
        })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

enum TemporaryLibraryImage {
    #[cfg(feature = "native-importer")]
    VerifiedSnapshot(LibrarySnapshot),
    ReloadShadow(PathBuf),
}

pub struct LoadedLibrary {
    // Keep the library handle alive for exported symbols and metadata.
    library: Option<DynamicLibrary>,
    unload: Option<unsafe extern "C" fn()>,
    exports: Vec<String>,
    functions: Vec<crate::exports::ExportedFunction>,
    meta: LibMeta,
    path: PathBuf,
    temporary_image: Option<TemporaryLibraryImage>,
    #[cfg(feature = "native-importer")]
    library_sha256: Option<Sha256Digest>,
}

impl core::fmt::Debug for LoadedLibrary {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("LoadedLibrary")
            .field("metadata", &self.meta)
            .field("source_path", &self.path)
            .field("loaded_image_path", &self.loaded_image_path())
            .finish_non_exhaustive()
    }
}

impl LoadedLibrary {
    #[cfg(all(test, feature = "native-importer"))]
    pub(crate) fn test_stub(name: &str) -> Self {
        Self {
            library: None,
            unload: None,
            exports: Vec::new(),
            functions: Vec::new(),
            meta: LibMeta {
                name: name.to_owned(),
                version: "0.1.0".to_owned(),
            },
            path: PathBuf::new(),
            temporary_image: None,
            library_sha256: None,
        }
    }

    fn cleanup_temporary_image(&mut self) {
        drop(self.library.take());
        if let Some(image) = self.temporary_image.take() {
            match image {
                #[cfg(feature = "native-importer")]
                TemporaryLibraryImage::VerifiedSnapshot(snapshot) => drop(snapshot),
                TemporaryLibraryImage::ReloadShadow(path) => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub fn metadata(&self) -> &LibMeta {
        &self.meta
    }

    pub fn loaded_image_path(&self) -> &Path {
        match self.temporary_image.as_ref() {
            #[cfg(feature = "native-importer")]
            Some(TemporaryLibraryImage::VerifiedSnapshot(snapshot)) => snapshot.path(),
            Some(TemporaryLibraryImage::ReloadShadow(path)) => path,
            _ => &self.path,
        }
    }

    #[cfg(feature = "native-importer")]
    pub fn native_importers(
        self: &Arc<Self>,
        engine_identity: impl Into<String>,
        expected_package: impl Into<String>,
    ) -> Result<Option<Vec<LoadedNativeImporter>>, DylibError> {
        let library_sha256 =
            self.library_sha256
                .clone()
                .ok_or_else(|| DylibError::UnverifiedNativeImporterLibrary {
                    library: self.meta.name.clone(),
                    path: self.path.clone(),
                })?;
        native_importer::load_native_importers(
            Arc::clone(self),
            engine_identity.into(),
            expected_package.into(),
            library_sha256,
        )
    }

    #[cfg(feature = "native-importer")]
    pub fn library_sha256(&self) -> Option<&Sha256Digest> {
        self.library_sha256.as_ref()
    }

    /// Resolve an optional copyable function pointer or value from this
    /// library.
    ///
    /// # Safety
    /// `T` must match the actual symbol type. The value, and any pointer it
    /// holds, is valid only while this library stays loaded, that is while this
    /// handle or another clone of its `Arc` is alive.
    pub(crate) unsafe fn symbol_value<T: Copy>(&self, symbol: &[u8]) -> Result<Option<T>, DylibError> {
        let Some(library) = self.library.as_ref() else {
            return Ok(None);
        };
        // SAFETY: This method's own `# Safety` section requires `T` to match the exported symbol
        // and limits the value's validity to this handle's lifetime, which is the requirement
        // `DynamicLibrary::symbol_value` places on `T`; `library` is borrowed from `self`, so the
        // image stays loaded during the lookup.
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
                symbol: String::from_utf8_lossy(symbol).trim_end_matches('\0').to_string(),
                source,
            }),
        }
    }
}

impl Drop for LoadedLibrary {
    fn drop(&mut self) {
        // This is the plugin's `unload`, not the registry's unload: importers and
        // retained C# images hold this handle, and can call in until it drops.
        crate::exports::retire(
            &self.meta.name,
            self.exports.iter().map(String::as_str).zip(&self.functions),
        );
        if let Some(unload) = self.unload.take() {
            // SAFETY: `unload` came from the description of the image `library`
            // maps, which drops only after this body, and the `load` contract
            // made its caller vouch for the plugin's `unload`. `take` runs it once.
            unsafe { unload() };
        }
        self.cleanup_temporary_image();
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
    /// all resolved code and its static description resident.
    ///
    /// # Safety
    ///
    /// Loading runs the library's initializers, its entry function and its
    /// `load` inside this process, and its `unload` runs when the last handle
    /// drops. Nothing here can check what they do. `path` must name a trusted
    /// acacia native plugin, built by `export_plugin!` or against
    /// `acacia_plugin.h`, whose initializers and those functions are sound to
    /// run.
    pub unsafe fn load(&mut self, path: &Path) -> Result<Arc<LoadedLibrary>, DylibError> {
        // SAFETY: the caller upholds this function's `# Safety` contract for
        // `path`, which is the one `load_inner` requires.
        unsafe {
            self.load_inner(
                path,
                path,
                None,
                #[cfg(feature = "native-importer")]
                None,
            )
        }
    }

    /// Load an immutable generation for consumers that retain native imports.
    ///
    /// # Safety
    ///
    /// The contract of [`load`](Self::load): loading runs the initializers, the
    /// entry function, `load` and `unload` of the library at `path`, which must
    /// be a trusted acacia native plugin that is sound to run.
    pub unsafe fn load_generation(&mut self, path: &Path) -> Result<Arc<LoadedLibrary>, DylibError> {
        let load_path = shadow_copy_for_reload(path)?;
        // SAFETY: `load_path` is a byte copy of `path`, so the caller's
        // contract for `path` covers it.
        let result = unsafe {
            self.load_inner(
                &load_path,
                path,
                Some(TemporaryLibraryImage::ReloadShadow(load_path.clone())),
                #[cfg(feature = "native-importer")]
                None,
            )
        };
        if result.is_err() {
            let _ = std::fs::remove_file(load_path);
        }
        result
    }

    /// Load a native plugin only when the file matches the host-attested
    /// library digest.
    ///
    /// # Safety
    ///
    /// The contract of [`load`](Self::load). The digest check proves the file
    /// is the one the host attested, not that its code is sound: the library
    /// with `expected_library_sha256` must be a trusted acacia native plugin
    /// whose initializers, entry function, `load` and `unload` are sound to run.
    #[cfg(feature = "native-importer")]
    pub unsafe fn load_verified(
        &mut self,
        path: &Path,
        expected_library_sha256: &Sha256Digest,
    ) -> Result<Arc<LoadedLibrary>, DylibError> {
        let snapshot = LibrarySnapshot::create(path)?;
        verify_library_digest(snapshot.path(), path, expected_library_sha256)?;
        crate::importer_dependencies::validate_importer_dependencies(snapshot.path())?;
        let load_path = snapshot.path().to_path_buf();
        // SAFETY: the snapshot at `load_path` has the digest the caller vouched
        // for under this function's `# Safety` contract.
        unsafe {
            self.load_inner(
                &load_path,
                path,
                Some(TemporaryLibraryImage::VerifiedSnapshot(snapshot)),
                Some(expected_library_sha256.clone()),
            )
        }
    }

    /// # Safety
    ///
    /// The contract of [`load`](Self::load) for the library at `load_path`.
    unsafe fn load_inner(
        &mut self,
        load_path: &Path,
        source_path: &Path,
        temporary_image: Option<TemporaryLibraryImage>,
        #[cfg(feature = "native-importer")] library_sha256: Option<Sha256Digest>,
    ) -> Result<Arc<LoadedLibrary>, DylibError> {
        // SAFETY: the caller upholds the `load` contract for `load_path`, which
        // is the one `load_library` requires.
        let plugin = unsafe { loader::load_library(load_path, source_path) }?;
        let description = plugin.description;
        if self.libraries.contains_key(&description.meta.name) {
            return Err(DylibError::DuplicateName {
                name: description.meta.name.clone(),
            });
        }
        description.run_load()?;

        let name = description.meta.name.clone();
        let loaded = Arc::new(LoadedLibrary {
            library: Some(plugin.library),
            unload: description.unload,
            exports: description.exports,
            functions: description.functions,
            meta: description.meta,
            path: source_path.to_path_buf(),
            temporary_image,
            #[cfg(feature = "native-importer")]
            library_sha256,
        });
        self.libraries.insert(name.clone(), Arc::clone(&loaded));

        Ok(loaded)
    }

    /// Unload a previously loaded library.
    pub fn unload(&mut self, name: &str) -> Result<(), DylibError> {
        if self.libraries.remove(name).is_none() {
            return Err(DylibError::NotLoaded { name: name.to_owned() });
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
                core::mem::forget(loaded);
                true
            }
            None => false,
        }
    }

    /// Reload a library by validating a new handle and then swapping it in.
    ///
    /// The library must already be loaded under `name`. If loading, validation or
    /// the new image's `load` fails, the previous library remains registered. So
    /// the new image's `load` runs before the old image's `unload`.
    ///
    /// # Safety
    ///
    /// The contract of [`load`](Self::load) for the library at `path`.
    #[cfg(feature = "hot-reload")]
    pub unsafe fn reload(&mut self, name: &str, path: &Path) -> Result<Arc<LoadedLibrary>, DylibError> {
        if !self.libraries.contains_key(name) {
            return Err(DylibError::NotLoaded { name: name.to_owned() });
        }

        let load_path = shadow_copy_for_reload(path)?;
        // SAFETY: `load_path` is a byte copy of `path`, so the caller's
        // contract for `path` covers it.
        let plugin = unsafe { loader::load_library(&load_path, path) }.and_then(|plugin| {
            if plugin.description.meta.name != name {
                return Err(DylibError::ReloadNameMismatch {
                    expected: name.to_owned(),
                    got: plugin.description.meta.name,
                });
            }
            plugin.description.run_load()?;
            Ok(plugin)
        });
        let plugin = match plugin {
            Ok(plugin) => plugin,
            Err(err) => {
                let _ = std::fs::remove_file(&load_path);
                return Err(err);
            }
        };

        let loaded_name = name.to_owned();
        let replacement = Arc::new(LoadedLibrary {
            library: Some(plugin.library),
            unload: plugin.description.unload,
            exports: plugin.description.exports,
            functions: plugin.description.functions,
            meta: plugin.description.meta,
            path: path.to_path_buf(),
            temporary_image: Some(TemporaryLibraryImage::ReloadShadow(load_path)),
            #[cfg(feature = "native-importer")]
            library_sha256: None,
        });
        self.libraries.insert(loaded_name, Arc::clone(&replacement));
        Ok(replacement)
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
            .ok_or_else(|| DylibError::NotLoaded { name: name.to_owned() })
    }

    /// Get the path a library was loaded from.
    pub fn library_path(&self, name: &str) -> Result<&Path, DylibError> {
        self.libraries
            .get(name)
            .map(|l| l.path.as_path())
            .ok_or_else(|| DylibError::NotLoaded { name: name.to_owned() })
    }

    /// A shared handle to a loaded library, which keeps it resident.
    pub fn library(&self, name: &str) -> Option<Arc<LoadedLibrary>> {
        self.libraries.get(name).cloned()
    }

    /// Check if a library is loaded.
    pub fn is_loaded(&self, name: &str) -> bool {
        self.libraries.contains_key(name)
    }

    /// Resolve an optional `Copy` symbol (a function pointer or plain value)
    /// from a loaded library by name.
    ///
    /// This is how a caller probes a plugin for a *secondary*, optional ABI it
    /// may or may not carry, one a plain plugin does not export. A missing
    /// symbol is therefore not an error: it returns `Ok(None)`. `Ok(Some(_))`
    /// means the symbol resolved; `Err(NotLoaded)` means the library name
    /// itself is unknown to the registry.
    ///
    /// # Safety
    /// `T` must match the actual type of the exported symbol. Any pointer the
    /// symbol yields (or that `T` transitively references) stays valid only
    /// while this library remains loaded; unloading or reloading it invalidates
    /// every such pointer.
    pub unsafe fn symbol_value<T: Copy>(&self, name: &str, symbol: &[u8]) -> Result<Option<T>, DylibError> {
        let loaded = self
            .libraries
            .get(name)
            .ok_or_else(|| DylibError::NotLoaded { name: name.to_owned() })?;
        // SAFETY: This function's `# Safety` contract (matching `T`, values valid only while the
        // library stays loaded) is the one `LoadedLibrary::symbol_value` requires, forwarded
        // unchanged; `loaded` is borrowed from `self.libraries`, so it cannot be unloaded during
        // the call.
        unsafe { loaded.symbol_value::<T>(symbol) }
    }
}

#[cfg(feature = "native-importer")]
fn verify_library_digest(snapshot_path: &Path, source_path: &Path, expected: &Sha256Digest) -> Result<(), DylibError> {
    let actual = hash_file(snapshot_path).map_err(|source| DylibError::IO {
        path: source_path.to_path_buf(),
        source,
    })?;
    if &actual == expected {
        Ok(())
    } else {
        Err(DylibError::LibraryDigestMismatch {
            path: source_path.to_path_buf(),
            expected: expected.clone(),
            actual,
        })
    }
}

fn shadow_copy_for_reload(path: &Path) -> Result<PathBuf, DylibError> {
    let counter = RELOAD_COPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("plugin");
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("dylib");
    let shadow_name = format!("{stem}.acacia-reload-{pid}-{counter}.{extension}");
    let shadow_path = directory.join(shadow_name);
    std::fs::copy(path, &shadow_path).map_err(|source| DylibError::IO {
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
