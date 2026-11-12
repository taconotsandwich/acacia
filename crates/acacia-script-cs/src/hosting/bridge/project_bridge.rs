use std::path::Path;

use super::CoreClrHost;
use super::callback::{callback_error, require_managed_abi};
use super::managed_types;
use crate::data_dispatch::DataDispatcher;
use crate::dispatch::{ManagedPlayDispatcher, ScriptDispatcher};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
    pub fn resolve_project_dispatchers(
        &self,
        assembly: &Path,
        assembly_stem: &str,
    ) -> Result<(ScriptDispatcher, DataDispatcher, ManagedPlayDispatcher), ScriptingError> {
        let bootstrap_type = format!(
            "{}, {assembly_stem}",
            managed_types::GENERATED_RUNTIME_BOOTSTRAP
        );

        require_managed_abi(
            &self.runtime,
            self.host_kind,
            assembly,
            &bootstrap_type,
            "NativeVersion",
        )?;

        let runtime = &self.runtime;
        let play_type = managed_types::PLAY_MODE_RUNTIME;
        // SAFETY: each generated `Native*` bootstrap method and each
        // `PlayModeRuntime` phase method is the `UnmanagedCallersOnly` entry
        // whose native signature is the type of the dispatcher field it fills.
        unsafe {
            let dispatch_packet = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativeDispatchPacket")
                .map_err(callback_error(&bootstrap_type, "NativeDispatchPacket"))?;
            let data_load = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativeDataLoad")
                .map_err(callback_error(&bootstrap_type, "NativeDataLoad"))?;
            let data_evict = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativeDataEvict")
                .map_err(callback_error(&bootstrap_type, "NativeDataEvict"))?;
            let data_reload = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativeDataReload")
                .map_err(callback_error(&bootstrap_type, "NativeDataReload"))?;
            let play_enter = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativePlayEnter")
                .map_err(callback_error(&bootstrap_type, "NativePlayEnter"))?;
            let play_exit = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativePlayExit")
                .map_err(callback_error(&bootstrap_type, "NativePlayExit"))?;
            let play_begin_exit = runtime
                .get_function_pointer(assembly, play_type, "BeginExit")
                .map_err(callback_error(play_type, "BeginExit"))?;
            let play_begin_generation = runtime
                .get_function_pointer(assembly, play_type, "BeginGeneration")
                .map_err(callback_error(play_type, "BeginGeneration"))?;
            let play_free = runtime
                .get_function_pointer(assembly, &bootstrap_type, "NativePlayFree")
                .map_err(callback_error(&bootstrap_type, "NativePlayFree"))?;

            Ok((
                ScriptDispatcher {
                    dispatch_packet: Some(dispatch_packet),
                },
                DataDispatcher {
                    load: Some(data_load),
                    evict: Some(data_evict),
                    reload: Some(data_reload),
                },
                ManagedPlayDispatcher {
                    enter: play_enter,
                    begin_generation: play_begin_generation,
                    begin_exit: play_begin_exit,
                    exit: play_exit,
                    free: play_free,
                },
            ))
        }
    }
}
