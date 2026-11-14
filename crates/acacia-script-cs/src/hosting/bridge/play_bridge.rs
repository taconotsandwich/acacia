use std::path::Path;

use super::CoreClrHost;
use super::callback::{callback_error, require_managed_abi};
use super::managed_types;
use crate::dispatch::ManagedPlayDispatcher;
use crate::hosting::nativeaot::{RegisterPluginLibraryFn, UnregisterPluginLibraryFn};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
    /// The managed hooks that tell the import resolver where a native plugin is.
    ///
    /// The resolver's table lives in the engine assembly, and each load context
    /// has its own copy of it. Pass the assembly whose load context holds the
    /// scripts: hooks resolved through any other path fill a table those
    /// scripts never read.
    pub fn plugin_library_hooks(
        &self,
        assembly: &Path,
    ) -> Result<(RegisterPluginLibraryFn, UnregisterPluginLibraryFn), ScriptingError> {
        let script_bridge = managed_types::SCRIPT_BRIDGE;
        // SAFETY: `ScriptBridge.RegisterPluginLibrary` and `UnregisterPluginLibrary`
        // are the `UnmanagedCallersOnly` entries whose native signatures are these
        // hook types.
        unsafe {
            let register = self
                .runtime
                .get_function_pointer(assembly, script_bridge, "RegisterPluginLibrary")
                .map_err(callback_error(script_bridge, "RegisterPluginLibrary"))?;
            let unregister = self
                .runtime
                .get_function_pointer(assembly, script_bridge, "UnregisterPluginLibrary")
                .map_err(callback_error(script_bridge, "UnregisterPluginLibrary"))?;
            Ok((register, unregister))
        }
    }

    pub fn resolve_play_dispatcher(
        &self,
        engine_dll: &Path,
    ) -> Result<ManagedPlayDispatcher, ScriptingError> {
        require_managed_abi(
            &self.runtime,
            self.host_kind,
            engine_dll,
            managed_types::NATIVE_ENTRY,
            "GetVersion",
        )?;
        let play_type = managed_types::PLAY_MODE_RUNTIME;
        let runtime = &self.runtime;
        // SAFETY: each `PlayModeRuntime` method is the `UnmanagedCallersOnly`
        // entry whose native signature is the type of the field it fills.
        unsafe {
            Ok(ManagedPlayDispatcher {
                enter: runtime
                    .get_function_pointer(engine_dll, play_type, "Enter")
                    .map_err(callback_error(play_type, "Enter"))?,
                begin_generation: runtime
                    .get_function_pointer(engine_dll, play_type, "BeginGeneration")
                    .map_err(callback_error(play_type, "BeginGeneration"))?,
                begin_exit: runtime
                    .get_function_pointer(engine_dll, play_type, "BeginExit")
                    .map_err(callback_error(play_type, "BeginExit"))?,
                exit: runtime
                    .get_function_pointer(engine_dll, play_type, "Exit")
                    .map_err(callback_error(play_type, "Exit"))?,
                free: runtime
                    .get_function_pointer(engine_dll, play_type, "Free")
                    .map_err(callback_error(play_type, "Free"))?,
            })
        }
    }
}
