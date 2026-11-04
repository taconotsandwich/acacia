use std::path::Path;

use crate::abi::{PLUGIN_ENTRY_PREFIX, PluginInfo};
use crate::description::{DescribedPlugin, read_description};
use crate::dynamic::DynamicLibrary;
use crate::error::DylibError;

type EntryFn = unsafe extern "C" fn() -> *const PluginInfo;

/// A library holding a plugin whose description checked out.
///
/// Only [`load_library`] builds one, so its caller's contract covers the
/// plugin's `load` and `unload`.
pub(crate) struct ValidatedPlugin {
    pub(crate) library: DynamicLibrary,
    pub(crate) description: DescribedPlugin,
}

/// Load a dynamic library, validate its plugin description, and resolve all
/// declared exports.
///
/// `load_path` is the file to open, and `source_path` the file it came from. A
/// plugin's entry symbol is named after the source, because the image opened
/// may be a copy under a generated name.
///
/// # Safety
///
/// Loading runs the library's initializers and its entry function, and the result
/// can run its `load` and `unload`. `load_path` must name a trusted acacia native
/// plugin whose initializers and those functions are sound to run.
pub(crate) unsafe fn load_library(
    load_path: &Path,
    source_path: &Path,
) -> Result<ValidatedPlugin, DylibError> {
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

    // SAFETY: `entry` was resolved with its exact signature, takes no arguments, and `lib`
    // keeps its code mapped for the call. The description it returns lives in this library,
    // which `ValidatedPlugin` keeps, and the caller vouched that the plugin is trusted.
    let description = unsafe { read_description(entry(), &library) }?;

    // C# imports by name, so each function has to be public under its name.
    for export in &description.exports {
        let export_symbol = format!("{export}\0");
        // SAFETY: the symbol is resolved as `*const ()` only to prove it exists; the value is
        // never dereferenced or called, so no type claim about the export is relied on, and
        // `export_symbol` ends with the NUL `format!` appended.
        let _symbol: libloading::Symbol<*const ()> = unsafe {
            lib.symbol(export_symbol.as_bytes())
        }
        .map_err(|_| DylibError::SymbolNotFound {
            library: description.meta.name.clone(),
            symbol: export.clone(),
        })?;
    }

    Ok(ValidatedPlugin {
        library: lib,
        description,
    })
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
