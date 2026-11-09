use std::path::Path;

use acacia_dylib::DynamicLibrary;

use super::{
    ManagedInitFn, ManagedVersionFn, NativeAotRuntime, RegisterPluginLibraryFn,
    UnregisterPluginLibraryFn,
};
use crate::data_dispatch::{DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn, ManagedScriptDispatchPacketFn,
};
use crate::hosting::runtime::ScriptingError;

/// Resolve the managed export `symbol` from `library` as `T`.
///
/// # Safety
///
/// `T` must be the native signature of the managed `[UnmanagedCallersOnly]`
/// export named `symbol`, and a safe `T` is only allowed when every call with
/// any argument values is sound. `library` must stay loaded for every call
/// through the returned value.
unsafe fn load_symbol<T: Copy>(
    library: &DynamicLibrary,
    symbol: &'static [u8],
    type_name: &str,
    method_name: &str,
) -> Result<T, ScriptingError> {
    // SAFETY: the caller upholds this function's `# Safety` contract, which is
    // the one `symbol_value` places on `T` and on the library's lifetime.
    unsafe { library.symbol_value(symbol) }.map_err(|e| ScriptingError::FunctionNotFound {
        type_name: type_name.to_owned(),
        method_name: format!("{method_name}: {}", acacia_dylib::format_error_chain(&e)),
    })
}

impl NativeAotRuntime {
    /// Resolve the generated static test bootstrap only for an explicit test run.
    /// Ordinary managed builds do not export it and never call this method.
    pub fn test_dispatch(&self) -> Result<super::ManagedTestDispatchFn, ScriptingError> {
        // SAFETY: `ManagedTestDispatchFn` is the native signature of the
        // generated `managed_test_dispatch` export, the alias `static_link.rs`
        // binds it to on iOS. `self._library` is a `ManuallyDrop` that is never
        // dropped, so the pointer stays callable.
        unsafe {
            load_symbol(
                &self._library,
                b"managed_test_dispatch\0",
                "GeneratedTestBootstrap",
                "managed_test_dispatch",
            )
        }
    }

    /// Load a NativeAOT-compiled shared library and resolve its entry points.
    pub fn load(lib_path: &Path) -> Result<Self, ScriptingError> {
        // A bare soname (no directory component) is resolved by the dynamic
        // linker's search path rather than the filesystem. This is how Android
        // loads the managed library from the read-only `nativeLibraryDir`,
        // where the runtime cannot name an absolute path. Only verify existence
        // for real filesystem paths, where a missing file yields a clearer
        // error than a raw `dlopen` failure would.
        let is_soname = match lib_path.parent() {
            Some(parent) => parent.as_os_str().is_empty(),
            None => true,
        };
        if !is_soname && !lib_path.exists() {
            return Err(ScriptingError::AssemblyNotFound(
                lib_path.display().to_string(),
            ));
        }

        // SAFETY: `lib_path` names the project's managed NativeAOT build
        // output, which the host runs as trusted code; loading it runs that
        // runtime's own initializers.
        let library = unsafe {
            DynamicLibrary::load(lib_path).map_err(|e| ScriptingError::FunctionNotFound {
                type_name: lib_path.display().to_string(),
                method_name: format!("library load: {}", acacia_dylib::format_error_chain(&e)),
            })?
        };

        // A successfully initialized NativeAOT runtime owns background threads
        // and TLS destructors whose code lives in this library. `dlclose` while
        // either survives leaves teardown callbacks pointing into unmapped
        // memory, so successful loads remain mapped until process termination.
        // Fields are evaluated in order, so `library` is still an ordinary
        // owner until the last field moves it, and a symbol-resolution failure
        // unloads it normally.
        //
        // SAFETY: each `T` below is the fn alias of the managed
        // `[UnmanagedCallersOnly(EntryPoint)]` export it names, the aliases
        // `static_link.rs` binds the same symbols to on iOS. Every lookup
        // borrows `library` before it moves into the `ManuallyDrop` that is
        // never dropped, so the resolved pointers stay callable.
        let runtime = unsafe {
            Self {
                init: load_symbol::<ManagedInitFn>(
                    &library,
                    b"acacia_managed_init\0",
                    "NativeEntry",
                    "acacia_managed_init",
                )?,
                version: load_symbol::<ManagedVersionFn>(
                    &library,
                    b"acacia_managed_version\0",
                    "NativeEntry",
                    "acacia_managed_version",
                )?,
                dispatch_packet: load_symbol::<ManagedScriptDispatchPacketFn>(
                    &library,
                    b"managed_script_dispatch_packet\0",
                    "ScriptBridge",
                    "managed_script_dispatch_packet",
                )?,
                data_load: load_symbol::<DataLoadFn>(
                    &library,
                    b"managed_data_load\0",
                    "DataBridge",
                    "managed_data_load",
                )?,
                data_evict: load_symbol::<DataEvictFn>(
                    &library,
                    b"managed_data_evict\0",
                    "DataBridge",
                    "managed_data_evict",
                )?,
                data_reload: load_symbol::<DataReloadFn>(
                    &library,
                    b"managed_data_reload\0",
                    "DataBridge",
                    "managed_data_reload",
                )?,
                play_enter: load_symbol::<ManagedPlayEnterFn>(
                    &library,
                    b"managed_play_enter\0",
                    "PlayModeRuntime",
                    "managed_play_enter",
                )?,
                play_begin_generation: load_symbol::<ManagedPlayBeginGenerationFn>(
                    &library,
                    b"managed_play_begin_generation\0",
                    "PlayModeRuntime",
                    "managed_play_begin_generation",
                )?,
                play_begin_exit: load_symbol::<ManagedPlayBeginExitFn>(
                    &library,
                    b"managed_play_begin_exit\0",
                    "PlayModeRuntime",
                    "managed_play_begin_exit",
                )?,
                play_exit: load_symbol::<ManagedPlayExitFn>(
                    &library,
                    b"managed_play_exit\0",
                    "PlayModeRuntime",
                    "managed_play_exit",
                )?,
                play_free: load_symbol::<ManagedPlayFreeFn>(
                    &library,
                    b"managed_play_free\0",
                    "PlayModeRuntime",
                    "managed_play_free",
                )?,
                register_plugin_library: Some(load_symbol::<RegisterPluginLibraryFn>(
                    &library,
                    b"managed_register_plugin_library\0",
                    "ScriptBridge",
                    "managed_register_plugin_library",
                )?),
                unregister_plugin_library: Some(load_symbol::<UnregisterPluginLibraryFn>(
                    &library,
                    b"managed_unregister_plugin_library\0",
                    "ScriptBridge",
                    "managed_unregister_plugin_library",
                )?),
                _library: std::mem::ManuallyDrop::new(library),
            }
        };
        Ok(runtime)
    }
}

#[cfg(test)]
#[path = "../../tests/hosting/nativeaot/dlopen/mod.rs"]
mod tests;
