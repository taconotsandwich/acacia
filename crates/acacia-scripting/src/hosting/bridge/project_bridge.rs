use std::path::Path;

use super::callback::{require_managed_abi_version, resolve_callback};
use super::CoreClrHost;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn,
    ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
    ManagedScriptDispatchPacketFn, ScriptDispatcher,
};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
    pub fn resolve_project_dispatchers(
        &self,
        assembly: &Path,
        assembly_stem: &str,
    ) -> Result<(ScriptDispatcher, DataDispatcher, ManagedPlayDispatcher), ScriptingError> {
        let bootstrap_type = format!("Acacia.Engine.GeneratedRuntimeBootstrap, {assembly_stem}");

        require_managed_abi_version(&self.runtime, assembly, &bootstrap_type, "NativeVersion")?;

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
            "Acacia.Engine.PlayModeRuntime, Acacia.Engine",
            "BeginExit",
        )?;
        let play_begin_generation = resolve_callback::<ManagedPlayBeginGenerationFn>(
            &self.runtime,
            assembly,
            "Acacia.Engine.PlayModeRuntime, Acacia.Engine",
            "BeginGeneration",
        )?;
        let play_free = resolve_callback::<ManagedPlayFreeFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativePlayFree",
        )?;
        // The startup-merge entry lives on the hand-written `PlayModeRuntime`
        // rather than the generated bootstrap, so resolve it there explicitly.
        let apply_project_renderer = resolve_callback::<ManagedApplyProjectRendererFn>(
            &self.runtime,
            assembly,
            "Acacia.Engine.PlayModeRuntime, Acacia.Engine",
            "ApplyProjectRenderer",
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
                apply_project_renderer: Some(apply_project_renderer),
            },
        ))
    }
}
