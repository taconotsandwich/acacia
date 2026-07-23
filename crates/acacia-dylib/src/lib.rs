pub mod abi;
#[cfg(feature = "loader")]
pub mod dynamic;
#[cfg(feature = "loader")]
pub mod error;
#[cfg(feature = "host-symbol")]
pub mod host_symbol;
#[cfg(feature = "native-importer")]
pub mod importer_wire;
pub mod last_error;
#[cfg(feature = "loader")]
pub(crate) mod loader;
#[cfg(feature = "native-importer")]
pub mod native_importer;
#[cfg(feature = "loader")]
pub mod registry;
#[cfg(feature = "hot-reload")]
pub mod watcher;

pub use abi::{ExportEntry, LibManifest, LibMeta, NativePluginEntry, ABI_V1};
#[cfg(feature = "loader")]
pub use dynamic::DynamicLibrary;
#[cfg(feature = "loader")]
pub use error::{format_error_chain, DylibError};
#[cfg(feature = "host-symbol")]
pub use host_symbol::main_program_symbol_value;
#[cfg(feature = "native-importer")]
pub use importer_wire::{
    decode_native_importer_message, encode_native_importer_message, NativeAnalyzeRequest,
    NativeAnalyzeResult, NativeFingerprintRequest, NativeFingerprintResult, NativeImportOutput,
    NativeImportProfile, NativeImportRequest, NativeImportResult, NativeTextureFormat,
};
pub use last_error::{get_last_error, set_last_error};
#[cfg(feature = "native-importer")]
pub use native_importer::{
    release_owned_native_importer_response, LoadedNativeImporter, NativeBytes,
    NativeImporterCallback, NativeImporterDeclaration, NativeImporterManifest,
    NativeImporterManifestCallback, NativeImporterReleaseCallback, NativeImporterResponse,
    NativeImporterStage, NATIVE_IMPORTER_MANIFEST_SYMBOL, NATIVE_IMPORTER_RESPONSE_ERROR,
    NATIVE_IMPORTER_RESPONSE_OK, NATIVE_IMPORTER_STAGE_AGGREGATE, NATIVE_IMPORTER_STAGE_SOURCE,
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
/// #[no_mangle]
/// pub extern "C" fn add(a: i32, b: i32) -> i32 { a + b }
///
/// #[no_mangle]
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
        name: $name:expr,
        version: $version:expr,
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
        #[no_mangle]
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
        #[no_mangle]
        pub extern "C" fn acacia_plugin_get_last_error() -> *const u8 {
            $crate::get_last_error()
        }

        // Compile-time verification that each listed name is a function item.
        $(const _: *const () = $fn_name as *const ();)*
    };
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
