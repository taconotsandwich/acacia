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
#[cfg(feature = "host")]
mod description;
#[cfg(feature = "library")]
pub mod dynamic;
mod entry_point;
#[cfg(feature = "library")]
pub mod error;
#[cfg(feature = "std")]
pub mod exports;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host-symbol")]
pub mod host_symbol;
#[cfg(feature = "importer-validation")]
pub mod importer_dependencies;
pub mod last_error;
#[cfg(feature = "std")]
pub mod linked;
#[cfg(feature = "loader")]
pub(crate) mod loader;
#[cfg(feature = "native-importer")]
pub mod native_importer;
#[cfg(feature = "importer-validation")]
pub mod prebuilt_library;
pub mod profiler;
#[cfg(feature = "loader")]
pub mod registry;
pub mod script;
#[cfg(feature = "hot-reload")]
pub mod watcher;

pub use abi::{
    EDITOR_FAILED, EDITOR_SERVICE, EDITOR_SERVICE_VERSION, EditorCommandFn, EditorEventFn, EditorService, LOG_DEBUG,
    LOG_ERROR, LOG_INFO, LOG_SERVICE, LOG_SERVICE_VERSION, LOG_TRACE, LOG_WARN, LibMeta, LogService, NativePluginEntry,
    PLUGIN_ABI, PLUGIN_ENTRY_PREFIX, PLUGIN_LOAD_FAILED, PLUGIN_OK, PROFILER_SERVICE, PROFILER_SERVICE_VERSION,
    PluginExport, PluginHost, PluginInfo, ProfilerService,
};
#[cfg(feature = "host")]
pub use description::PluginFault;
#[cfg(feature = "library")]
pub use dynamic::DynamicLibrary;
pub use entry_point::{EntryPointFault, guard_entry_point};
#[doc(hidden)]
pub use entry_point::{no_plugin_load, run_plugin_load, run_plugin_unload};
#[cfg(feature = "library")]
pub use error::{DylibError, format_error_chain};
#[cfg(all(feature = "std", any(feature = "loader", feature = "host-symbol")))]
pub use exports::acacia_plugin_check_export;
#[cfg(feature = "std")]
pub use exports::{ExportedFunction, PluginFunctionError, find_export, plugin_function};
#[cfg(feature = "host")]
pub use host::register_service;
#[cfg(feature = "host-symbol")]
pub use host_symbol::{HostSymbolError, main_program_symbol_value};
#[cfg(any(feature = "loader", feature = "host-symbol"))]
pub use last_error::acacia_plugin_last_error;
pub use last_error::{get_last_error, set_last_error};
#[cfg(feature = "std")]
#[doc(hidden)]
pub use linkme as __linkme;
#[cfg(feature = "native-importer")]
pub use native_importer::{
    LoadedNativeImporter, NATIVE_IMPORTER_ABI, NATIVE_IMPORTER_MANIFEST_SYMBOL, NATIVE_IMPORTER_RESPONSE_ERROR,
    NATIVE_IMPORTER_RESPONSE_OK, NativeBytes, NativeImporterCallback, NativeImporterDeclaration,
    NativeImporterManifest, NativeImporterManifestCallback, NativeImporterReleaseCallback, NativeImporterResponse,
    release_owned_native_importer_response,
};
#[cfg(feature = "loader")]
pub use registry::{FunctionRegistry, LoadedLibrary};

// What `#[asset_importer]` expands to, and the raw native importer ABI under
// it, which a plugin reaches as `acacia::__private::plugin` and never names by
// hand: the attribute builds the declaration, callback, manifest and export.
#[cfg(feature = "native-importer")]
#[doc(hidden)]
pub mod __private {
    pub use crate::export_plugin;
    pub use crate::native_importer::{
        NATIVE_IMPORTER_ABI, NativeBytes, NativeImporterCallback, NativeImporterDeclaration, NativeImporterExport,
        NativeImporterManifest, NativeImporterReleaseCallback, NativeImporterResponse,
        release_owned_native_importer_response,
    };
    pub use acacia_import_protocol::{decode_importer_request, encode_importer_response};
}
#[cfg(feature = "hot-reload")]
pub use watcher::{LibWatcher, WatchEvent};

/// Declares a Rust plugin: its description, and the entry symbol the engine finds
/// it by, named after this crate's library. Once the engine has loaded the plugin,
/// [`set_last_error`] reaches the engine, where C#'s `PluginError` reads it.
///
/// # Example
///
/// ```ignore
/// use acacia_dylib::export_plugin;
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn add(a: i32, b: i32) -> i32 { a + b }
///
/// #[unsafe(no_mangle)]
/// pub extern "C" fn get_value() -> i32 { 42 }
///
/// export_plugin! {
///     name: "my_plugin",
///     version: "0.1.0",
///     exports: [add, get_value],
/// }
/// ```
///
/// A list like that exports the functions without signatures, so generated
/// bindings refuse to call them. A plugin with an API file instead names the table
/// acacia-bindgen generates from it, which carries each signature and doesn't
/// compile unless each function has the type the API file gives it:
///
/// ```ignore
/// include!("my_plugin_exports.rs");
///
/// export_plugin! {
///     name: "my_plugin",
///     version: "0.1.0",
///     exports: MY_PLUGIN_EXPORTS,
/// }
/// ```
///
/// `load` and `unload` are optional. `load` takes `&PluginHost` and returns
/// `Result<(), E>` where `E: Display`, and `unload` takes nothing. A panic in either stays inside
/// the plugin, and in `load` it refuses the plugin like an `Err`:
///
/// ```ignore
/// export_plugin! {
///     name: "my_plugin",
///     version: "0.1.0",
///     exports: [add],
///     load: on_load,
///     unload: on_unload,
/// }
/// ```
#[macro_export]
macro_rules! export_plugin {
    (
        name: $name:expr,
        version: $version:expr,
        exports: [$($fn_name:ident),* $(,)?],
        $(load: $load:path,)?
        $(unload: $unload:path,)?
    ) => {
        $crate::export_plugin! {
            name: $name,
            version: $version,
            exports: &[
                $($crate::PluginExport {
                    name: concat!(stringify!($fn_name), "\0").as_ptr().cast(),
                    function: $fn_name as *const (),
                    signature: ::core::ptr::null(),
                },)*
            ],
            $(load: $load,)?
            $(unload: $unload,)?
        }
    };
    (
        name: $name:expr,
        version: $version:expr,
        exports: $exports:expr,
        $(load: $load:path,)?
        $(unload: $unload:path,)?
    ) => {
        const _: () = {
            const EXPORTS: &[$crate::PluginExport] = $exports;

            // A const reference, like `EXPORTS`, not a static: the descriptor holds
            // raw pointers, so it is not `Sync`, and the referent lives in static
            // memory for the program's life.
            const INFO: &$crate::PluginInfo = &$crate::PluginInfo {
                struct_size: ::core::mem::size_of::<$crate::PluginInfo>() as u32,
                abi_version: $crate::PLUGIN_ABI,
                name: concat!($name, "\0").as_ptr().cast(),
                version: concat!($version, "\0").as_ptr().cast(),
                exports: EXPORTS.as_ptr(),
                export_count: EXPORTS.len(),
                load: $crate::__plugin_hook!(load $($load)?),
                unload: $crate::__plugin_hook!(unload $($unload)?),
            };

            /// The plugin's entry point. Called by the engine at load time.
            #[unsafe(export_name = concat!("acacia_plugin_entry_", env!("CARGO_CRATE_NAME")))]
            pub extern "C" fn entry() -> *const $crate::PluginInfo {
                INFO
            }

            $crate::__plugin_link_record!(entry);
        };
    };
}

/// Records a plugin's entry for a host it links into. A no-std host has no plugin
/// lifecycle to run, so it carries no records.
#[cfg(feature = "std")]
#[doc(hidden)]
#[macro_export]
macro_rules! __plugin_link_record {
    ($entry:ident) => {
        #[$crate::__linkme::distributed_slice($crate::linked::LINKED_PLUGINS)]
        #[linkme(crate = $crate::__linkme)]
        static LINKED_ENTRY: extern "C" fn() -> *const $crate::PluginInfo = $entry;
    };
}

#[cfg(not(feature = "std"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __plugin_link_record {
    ($entry:ident) => {};
}

/// One hook of [`export_plugin!`]: a C thunk around the plugin's Rust function, or
/// for an `unload` it doesn't declare, nothing.
#[doc(hidden)]
#[macro_export]
macro_rules! __plugin_hook {
    (load) => {
        $crate::__plugin_hook!(load $crate::no_plugin_load)
    };
    (unload) => {
        None
    };
    (load $load:path) => {{
        unsafe extern "C" fn load(host: *const $crate::PluginHost) -> i32 {
            // SAFETY: the engine calls `load` only with its own host table, the
            // pointer `run_plugin_load` requires.
            unsafe { $crate::run_plugin_load(host, $load) }
        }
        Some(load)
    }};
    (unload $unload:path) => {{
        unsafe extern "C" fn unload() {
            $crate::run_plugin_unload($unload)
        }
        Some(unload)
    }};
}

/// Managed import names owned by the engine's dedicated resolvers.
pub fn is_engine_import_name(name: &str) -> bool {
    matches!(name, "acacia_ffi" | "acacia_net" | "acacia_http_server")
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
