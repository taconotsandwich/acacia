use std::ffi::CStr;
use std::panic::catch_unwind;
use std::path::Path;

use crate::abi::{LibManifest, LibMeta, ABI_VERSION};
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;

type ManifestFn = unsafe extern "C-unwind" fn() -> LibManifest;

/// Load a dynamic library, validate its manifest, and resolve all declared exports.
///
/// Returns the library handle, metadata, and list of validated export names.
pub(crate) fn load_library(
    path: &Path,
) -> Result<(DynamicLibrary, LibMeta, Vec<String>), DylibError> {
    let lib = unsafe { DynamicLibrary::load(path) }.map_err(|source| DylibError::LoadFailed {
        path: path.to_path_buf(),
        source,
    })?;

    let manifest_fn: libloading::Symbol<ManifestFn> = unsafe { lib.symbol(b"_acacia_manifest\0") }
        .map_err(|source| DylibError::LoadFailed {
            path: path.to_path_buf(),
            source,
        })?;

    let path_display = path.display().to_string();

    // Call the manifest function inside catch_unwind to handle panics.
    let manifest =
        catch_unwind(|| unsafe { manifest_fn() }).map_err(|_| DylibError::ManifestPanic {
            library: path_display.clone(),
        })?;

    // Validate ABI version.
    if manifest.abi_version != ABI_VERSION {
        return Err(DylibError::AbiMismatch {
            expected: ABI_VERSION,
            got: manifest.abi_version,
        });
    }

    // Read the name and version strings.
    let name = unsafe { read_c_str(manifest.name) }.ok_or_else(|| DylibError::ManifestPanic {
        library: path_display.clone(),
    })?;

    let version =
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
        unsafe { std::slice::from_raw_parts(manifest.exports, manifest.export_count) };

    let mut export_names = Vec::with_capacity(manifest.export_count);
    for entry in exports_slice {
        let sym_name =
            unsafe { read_c_str(entry.name) }.ok_or_else(|| DylibError::ManifestPanic {
                library: name.clone(),
            })?;

        // Verify the symbol actually exists in the library.
        let sym_name_bytes = format!("{}\0", sym_name);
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
    let cstr = unsafe { CStr::from_ptr(ptr as *const std::ffi::c_char) };
    cstr.to_str().ok().map(|s| s.to_owned())
}
