#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

use alloc::{format, string::String};

pub mod abi;
#[cfg(feature = "library")]
pub mod dynamic;
mod entry_point;
#[cfg(feature = "library")]
pub mod error;
#[cfg(feature = "host-symbol")]
pub mod host_symbol;
#[cfg(feature = "importer-validation")]
pub mod importer_dependencies;
pub mod last_error;
#[cfg(feature = "loader")]
pub(crate) mod loader;
#[cfg(feature = "native-importer")]
pub mod native_importer;
#[cfg(feature = "loader")]
pub mod registry;
#[cfg(feature = "hot-reload")]
pub mod watcher;

pub use abi::{ABI_V1, ExportEntry, LibManifest, LibMeta, NativePluginEntry};
#[cfg(feature = "library")]
pub use dynamic::DynamicLibrary;
pub use entry_point::{EntryPointFault, guard_entry_point};
#[cfg(feature = "library")]
pub use error::{DylibError, format_error_chain};
#[cfg(feature = "host-symbol")]
pub use host_symbol::main_program_symbol_value;
pub use last_error::{get_last_error, set_last_error};
#[cfg(feature = "native-importer")]
pub use native_importer::{
    LoadedNativeImporter, NATIVE_IMPORTER_MANIFEST_SYMBOL, NATIVE_IMPORTER_RESPONSE_ERROR,
    NATIVE_IMPORTER_RESPONSE_OK, NativeBytes, NativeImporterCallback, NativeImporterDeclaration,
    NativeImporterManifest, NativeImporterManifestCallback, NativeImporterReleaseCallback,
    NativeImporterResponse, release_owned_native_importer_response,
};
#[cfg(feature = "loader")]
pub use registry::{FunctionRegistry, LoadedLibrary};
#[cfg(feature = "hot-reload")]
pub use watcher::{LibWatcher, WatchEvent};

/// Declares the plugin manifest and validates that all listed exports exist as symbols.
///
/// In addition to `_acacia_manifest`, this also emits an
/// `acacia_plugin_get_last_error` C symbol so a C# caller can read the
/// per-thread error message set by [`set_last_error`] after a failed plugin
/// call. It is a dlsym-able symbol, not a declared export, so it does not
/// appear in the manifest's `exports` list.
///
/// # Example
///
/// ```ignore
/// use acacia_dylib::export_lib;
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn add(a: i32, b: i32) -> i32 { a + b }
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn get_value() -> i32 { 42 }
///
/// export_lib! {
///     name: "my_plugin",
///     version: "0.1.0",
///     exports: [add, get_value],
/// }
/// ```
#[macro_export]
macro_rules! export_lib {
    (
        name: $name:expr_2021,
        version: $version:expr_2021,
        exports: [$($fn_name:ident),* $(,)?],
    ) => {
        // Build a static array of ExportEntry from the listed names.
        const _ACACIA_EXPORT_ENTRIES: &[$crate::ExportEntry] = &[
            $($crate::ExportEntry {
                name: concat!(stringify!($fn_name), "\0").as_ptr(),
            },)*
        ];

        /// Plugin manifest entry point. Called by the engine at load time.
        ///
        /// The manifest uses `extern "C-unwind"` so the loader can catch
        /// manifest panics before they cross into engine code.
        #[unsafe(no_mangle)]
        pub extern "C-unwind" fn _acacia_manifest() -> $crate::LibManifest {
            $crate::LibManifest {
                name: concat!($name, "\0").as_ptr(),
                version: concat!($version, "\0").as_ptr(),
                abi_version: $crate::ABI_V1,
                exports: _ACACIA_EXPORT_ENTRIES.as_ptr(),
                export_count: _ACACIA_EXPORT_ENTRIES.len(),
            }
        }

        /// Per-thread last-error getter. Called by the engine (via C#) after a
        /// failed plugin call to read the message set by `set_last_error`.
        ///
        /// Returns a pointer to a NUL-terminated UTF-8 string, or an empty
        /// string if no error has been set on the calling thread.
        #[unsafe(no_mangle)]
        pub extern "C" fn acacia_plugin_get_last_error() -> *const u8 {
            $crate::get_last_error()
        }

        // Compile-time verification that each listed name is a function item.
        $(const _: *const () = $fn_name as *const ();)*
    };
}

/// Managed import names owned by the engine's dedicated resolvers.
pub fn is_engine_import_name(name: &str) -> bool {
    matches!(name, "acacia_ffi" | "acacia_net" | "acacia_http")
}

/// Helper to derive the platform-specific dynamic library filename.
///
/// Given a crate name like `pathfinding` and profile `debug`, returns
/// the expected output path relative to the crate directory.
pub fn dylib_filename(crate_name: &str) -> String {
    let lib_name = crate_name.replace('-', "_");
    if cfg!(target_os = "macos") {
        format!("lib{}.dylib", lib_name)
    } else if cfg!(target_os = "linux") {
        format!("lib{}.so", lib_name)
    } else if cfg!(target_os = "windows") {
        format!("{}.dll", lib_name)
    } else {
        format!("lib{}.so", lib_name)
    }
}

/// Derive the full path to a plugin's compiled dylib.
#[cfg(feature = "std")]
pub fn dylib_output_path(
    crate_dir: &std::path::Path,
    crate_name: &str,
    profile: &str,
) -> std::path::PathBuf {
    let dir = if profile == "release" {
        "release"
    } else {
        "debug"
    };
    crate_dir
        .join("target")
        .join(dir)
        .join(dylib_filename(crate_name))
}

/// The directory under a plugin's target directory that holds the generated
/// script-manifest inspection crate for one target triple and profile, and the
/// document that crate's image emits.
#[cfg(feature = "std")]
const SCRIPT_MANIFEST_DIR: &str = "acacia-script-inspect";

/// The document the inspection image writes into that directory.
#[cfg(feature = "std")]
const SCRIPT_MANIFEST_NAME: &str = "scripts.json";

/// Derive the full path to the script manifest a plugin's own image publishes.
///
/// One rule for the two ends of the document: the build generates the
/// inspection crate here and runs its image to write the file, and the editor
/// reads that file back instead of loading the plugin. `target_triple` names the
/// machine the image runs on and `profile` the artifact layout directory the
/// plugin was built under - both taken verbatim, so a plugin can carry a
/// document per host and profile side by side.
#[cfg(feature = "std")]
pub fn script_manifest_output_path(
    crate_dir: &std::path::Path,
    target_triple: &str,
    profile: &str,
) -> std::path::PathBuf {
    crate_dir
        .join("target")
        .join(SCRIPT_MANIFEST_DIR)
        .join(target_triple)
        .join(profile)
        .join(SCRIPT_MANIFEST_NAME)
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/paths/mod.rs"]
mod tests;
