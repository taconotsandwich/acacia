use core::ffi::{CStr, c_char};
use std::path::Path;

use crate::abi::{LibMeta, PLUGIN_ABI, PLUGIN_ENTRY_PREFIX, PluginInfo};
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;

type EntryFn = unsafe extern "C" fn() -> *const PluginInfo;

/// Load a dynamic library, validate its plugin description, and resolve all
/// declared exports.
///
/// `load_path` is the file to open, and `source_path` the file it came from. A
/// plugin's entry symbol is named after the source, because the image opened
/// may be a copy under a generated name.
///
/// Returns the library handle, metadata, and list of validated export names.
///
/// # Safety
///
/// Loading runs the library's initializers and its entry function. `load_path` must name a
/// trusted acacia native plugin whose initializers and entry function are sound to run now.
pub(crate) unsafe fn load_library(
    load_path: &Path,
    source_path: &Path,
) -> Result<(DynamicLibrary, LibMeta, Vec<String>), DylibError> {
    // SAFETY: the caller vouches that `load_path` is a trusted acacia plugin whose initializers
    // are sound to run, which is all `DynamicLibrary::load` asks; the path is only borrowed for
    // the call.
    let lib =
        unsafe { DynamicLibrary::load(load_path) }.map_err(|source| DylibError::LoadFailed {
            path: load_path.to_path_buf(),
            source,
        })?;

    let library = library_name(source_path).ok_or_else(|| DylibError::Io {
        path: source_path.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "dynamic library path must name a file in UTF-8",
        ),
    })?;
    let symbol = format!("{PLUGIN_ENTRY_PREFIX}{library}");
    // SAFETY: the entry symbol is the one `export_plugin!` and `acacia_plugin.h` define, with the
    // signature `extern "C" fn() -> *const PluginInfo`, exactly `EntryFn`; the `Symbol` borrows
    // `lib`, which stays alive until this function returns it, and the name ends with the NUL
    // `format!` appended.
    let entry: libloading::Symbol<EntryFn> = unsafe {
        lib.symbol(format!("{symbol}\0").as_bytes())
    }
    .map_err(|_| DylibError::EntryNotFound {
        path: source_path.to_path_buf(),
        symbol,
    })?;

    let invalid = |reason: &str| DylibError::InvalidPlugin {
        library: library.clone(),
        reason: reason.to_owned(),
    };

    // SAFETY: `entry` was resolved with its exact signature, takes no arguments, and `lib`
    // keeps its code mapped for the call.
    let info = unsafe { entry() };
    if info.is_null() {
        return Err(invalid("its entry returned null"));
    }
    // Every ABI version starts with these two fields. Read them before trusting
    // the rest of the layout.
    // SAFETY: `info` is non-null and, under every plugin ABI, points at a description in the
    // plugin's static data that starts with these two `u32` fields; `lib` keeps it mapped.
    let (struct_size, abi_version) = unsafe { ((*info).struct_size, (*info).abi_version) };
    if abi_version != PLUGIN_ABI {
        return Err(DylibError::AbiMismatch {
            expected: PLUGIN_ABI,
            got: abi_version,
        });
    }
    if (struct_size as usize) < size_of::<PluginInfo>() {
        return Err(invalid("its description is smaller than this ABI's"));
    }
    // SAFETY: the description matches this ABI and is at least `PluginInfo`'s size, so it is a
    // whole `PluginInfo` in static data that `lib` keeps mapped while it is borrowed here.
    let info = unsafe { &*info };

    // SAFETY: under `PLUGIN_ABI`, `name` and `version` are null or NUL-terminated strings in the
    // plugin's static data, which `lib` keeps mapped; `read_c_str` handles the null case.
    let name =
        unsafe { read_c_str(info.name) }.ok_or_else(|| invalid("its name is null or not UTF-8"))?;
    // SAFETY: as for `name` above.
    let version = unsafe { read_c_str(info.version) }
        .ok_or_else(|| invalid("its version is null or not UTF-8"))?;

    if info.export_count == 0 && info.load.is_none() && info.unload.is_none() {
        return Err(DylibError::EmptyPlugin { library: name });
    }
    if info.export_count != 0 && info.exports.is_null() {
        return Err(invalid("it declares exports through a null table"));
    }
    let exports = if info.export_count == 0 {
        &[]
    } else {
        // SAFETY: `exports` was checked non-null and `export_count` non-zero above; under
        // `PLUGIN_ABI` it addresses `export_count` initialized `PluginExport` values in the
        // plugin's static data, which `lib` keeps mapped while the slice is used.
        unsafe { core::slice::from_raw_parts(info.exports, info.export_count) }
    };

    let mut export_names = Vec::with_capacity(exports.len());
    for export in exports {
        // SAFETY: each export's `name` comes from the table read above: null or a
        // NUL-terminated static string in the still-loaded image, as `read_c_str` requires.
        let export_name = unsafe { read_c_str(export.name) }
            .ok_or_else(|| invalid("an export's name is null or not UTF-8"))?;
        if export.function.is_null() {
            return Err(invalid("an export has a null function"));
        }

        // C# imports by name, so the function has to be public under that name.
        let export_symbol = format!("{export_name}\0");
        // SAFETY: the symbol is resolved as `*const ()` only to prove it exists; the value is
        // never dereferenced or called, so no type claim about the export is relied on, and
        // `export_symbol` ends with the NUL `format!` appended.
        let _symbol: libloading::Symbol<*const ()> = unsafe {
            lib.symbol(export_symbol.as_bytes())
        }
        .map_err(|_| DylibError::SymbolNotFound {
            library: name.clone(),
            symbol: export_name.clone(),
        })?;

        export_names.push(export_name);
    }

    let meta = LibMeta { name, version };
    Ok((lib, meta, export_names))
}

/// The name a library file carries: `libfoo.so`, `libfoo.dylib` and `foo.dll` are
/// all `foo`. `-` becomes `_`, matching [`crate::dylib_filename`].
fn library_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let stem = if cfg!(target_os = "windows") {
        stem
    } else {
        stem.strip_prefix("lib").unwrap_or(stem)
    };
    Some(stem.replace('-', "_"))
}

/// Read a null-terminated UTF-8 string from a raw pointer.
///
/// # Safety
/// The pointer must be null or point to a valid null-terminated byte sequence.
unsafe fn read_c_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` was checked non-null above, and this function's `# Safety` section requires it
    // to address a NUL-terminated byte sequence; the bytes are copied into an owned `String` before
    // returning, so the borrow ends here.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().ok().map(|s| s.to_owned())
}
