use core::ffi::{CStr, c_char};
use std::panic::catch_unwind;
use std::path::Path;

use crate::abi::{ABI_V1, LibManifest, LibMeta};
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;

type ManifestFn = unsafe extern "C-unwind" fn() -> LibManifest;

/// Load a dynamic library, validate its manifest, and resolve all declared exports.
///
/// Returns the library handle, metadata, and list of validated export names.
///
/// # Safety
///
/// Loading runs the library's initializers and its `_acacia_manifest` function. `path` must name
/// a trusted acacia native plugin whose initializers and manifest function are sound to run now.
pub(crate) unsafe fn load_library(
    path: &Path,
) -> Result<(DynamicLibrary, LibMeta, Vec<String>), DylibError> {
    // SAFETY: the caller vouches that `path` is a trusted acacia plugin whose initializers are
    // sound to run, which is all `DynamicLibrary::load` asks; the path is only borrowed for the
    // call.
    let lib = unsafe { DynamicLibrary::load(path) }.map_err(|source| DylibError::LoadFailed {
        path: path.to_path_buf(),
        source,
    })?;

    // SAFETY: `_acacia_manifest` is the symbol `export_lib!` generates with the signature
    // `extern "C-unwind" fn() -> LibManifest`, exactly `ManifestFn`; the `Symbol` borrows `lib`,
    // which stays alive until this function returns it.
    let manifest_fn: libloading::Symbol<ManifestFn> = unsafe { lib.symbol(b"_acacia_manifest\0") }
        .map_err(|source| DylibError::LoadFailed {
            path: path.to_path_buf(),
            source,
        })?;

    let path_display = path.display().to_string();

    // Call the manifest function inside catch_unwind to handle panics.
    let manifest =
        // SAFETY: `manifest_fn` was resolved with its exact `export_lib!` signature, takes no
        // arguments, and `lib` keeps its code mapped for the call; it is a `C-unwind` function, so
        // a panic inside it may unwind into this `catch_unwind`.
        catch_unwind(|| unsafe { manifest_fn() }).map_err(|_| DylibError::ManifestPanic {
            library: path_display.clone(),
        })?;

    // Validate ABI version.
    if manifest.abi_version != ABI_V1 {
        return Err(DylibError::AbiMismatch {
            expected: ABI_V1,
            got: manifest.abi_version,
        });
    }

    // Read the name and version strings.
    // SAFETY: `manifest.abi_version` matched `ABI_V1` above, and under that ABI `name` is null or a
    // NUL-terminated UTF-8 string in the plugin's static data, which `lib` keeps mapped;
    // `read_c_str` handles the null case.
    let name = unsafe { read_c_str(manifest.name) }.ok_or_else(|| DylibError::ManifestPanic {
        library: path_display.clone(),
    })?;

    let version =
        // SAFETY: Under the `ABI_V1` layout checked above, `version` is null or a NUL-terminated
        // static string inside the still-loaded image, which is what `read_c_str` requires.
        unsafe { read_c_str(manifest.version) }.ok_or_else(|| DylibError::ManifestPanic {
            library: path_display.clone(),
        })?;

    // Validate non-empty exports.
    if manifest.export_count == 0 {
        return Err(DylibError::EmptyManifest {
            library: name.clone(),
        });
    }
    if manifest.exports.is_null() {
        return Err(DylibError::ManifestPanic {
            library: name.clone(),
        });
    }

    // Resolve each declared export symbol.
    let exports_slice =
        // SAFETY: `exports` was checked non-null and `export_count` non-zero above; under `ABI_V1`
        // it addresses `export_count` initialized `ExportEntry` values in the plugin's static data,
        // which `lib` keeps mapped while the slice is used.
        unsafe { core::slice::from_raw_parts(manifest.exports, manifest.export_count) };

    let mut export_names = Vec::with_capacity(manifest.export_count);
    for entry in exports_slice {
        let sym_name =
            // SAFETY: Each `ExportEntry.name` comes from the `ABI_V1` export table read above: null
            // or a NUL-terminated static string in the still-loaded image, as `read_c_str`
            // requires.
            unsafe { read_c_str(entry.name) }.ok_or_else(|| DylibError::ManifestPanic {
                library: name.clone(),
            })?;

        // Verify the symbol actually exists in the library.
        let sym_name_bytes = format!("{}\0", sym_name);
        // SAFETY: The symbol is resolved as `*const ()` only to prove it exists; the value is never
        // dereferenced or called, so no type claim about the export is relied on, and
        // `sym_name_bytes` ends with the NUL `format!` appended.
        let _sym: libloading::Symbol<*const ()> = unsafe { lib.symbol(sym_name_bytes.as_bytes()) }
            .map_err(|_| DylibError::SymbolNotFound {
                library: name.clone(),
                symbol: sym_name.clone(),
            })?;

        export_names.push(sym_name);
    }

    let meta = LibMeta { name, version };
    Ok((lib, meta, export_names))
}

/// Read a null-terminated UTF-8 string from a raw pointer.
///
/// # Safety
/// The pointer must point to a valid null-terminated byte sequence.
unsafe fn read_c_str(ptr: *const u8) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` was checked non-null above, and this function's `# Safety` section requires it
    // to address a NUL-terminated byte sequence; the bytes are copied into an owned `String` before
    // returning, so the borrow ends here.
    let cstr = unsafe { CStr::from_ptr(ptr as *const c_char) };
    cstr.to_str().ok().map(|s| s.to_owned())
}
