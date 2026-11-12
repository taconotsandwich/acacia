use std::path::Path;

use super::CoreClrHost;
use super::callback::{callback_error, require_managed_abi};
use super::managed_types;
use crate::dispatch::ManagedPlayDispatcher;
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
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
