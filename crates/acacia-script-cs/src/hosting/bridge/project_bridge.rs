use std::path::Path;

use super::CoreClrHost;
use super::callback::{require_managed_abi, resolve_callback};
use super::managed_types;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn, ManagedPlayDispatcher,
    ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn, ManagedScriptDispatchPacketFn,
    ScriptDispatcher,
};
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

        let dispatch_packet = resolve_callback::<ManagedScriptDispatchPacketFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeDispatchPacket",
        )?;
        let data_load = resolve_callback::<DataLoadFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeDataLoad",
        )?;
        let data_evict = resolve_callback::<DataEvictFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeDataEvict",
        )?;
        let data_reload = resolve_callback::<DataReloadFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeDataReload",
        )?;

        let play_enter = resolve_callback::<ManagedPlayEnterFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativePlayEnter",
        )?;
        let play_exit = resolve_callback::<ManagedPlayExitFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativePlayExit",
        )?;
        let play_begin_exit = resolve_callback::<ManagedPlayBeginExitFn>(
            &self.runtime,
            assembly,
            managed_types::PLAY_MODE_RUNTIME,
            "BeginExit",
        )?;
        let play_begin_generation = resolve_callback::<ManagedPlayBeginGenerationFn>(
            &self.runtime,
            assembly,
            managed_types::PLAY_MODE_RUNTIME,
            "BeginGeneration",
        )?;
        let play_free = resolve_callback::<ManagedPlayFreeFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativePlayFree",
        )?;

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
