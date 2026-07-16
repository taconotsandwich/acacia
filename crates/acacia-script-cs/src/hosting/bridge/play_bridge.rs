use std::path::Path;

use super::callback::{require_managed_abi_version, resolve_callback};
use super::CoreClrHost;
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn,
    ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
    pub fn resolve_play_dispatcher(
        &self,
        engine_dll: &Path,
    ) -> Result<ManagedPlayDispatcher, ScriptingError> {
        require_managed_abi_version(
            &self.runtime,
            engine_dll,
            "Acacia.Engine.NativeEntry, Acacia.Engine",
            "GetVersion",
        )?;
        let play_type = "Acacia.Engine.PlayModeRuntime, Acacia.Engine";
        let enter =
            resolve_callback::<ManagedPlayEnterFn>(&self.runtime, engine_dll, play_type, "Enter")?;
        let begin_generation = resolve_callback::<ManagedPlayBeginGenerationFn>(
            &self.runtime,
            engine_dll,
            play_type,
            "BeginGeneration",
        )?;
        let begin_exit = resolve_callback::<ManagedPlayBeginExitFn>(
            &self.runtime,
            engine_dll,
            play_type,
            "BeginExit",
        )?;
        let exit =
            resolve_callback::<ManagedPlayExitFn>(&self.runtime, engine_dll, play_type, "Exit")?;
        let free =
            resolve_callback::<ManagedPlayFreeFn>(&self.runtime, engine_dll, play_type, "Free")?;
        let apply_project_renderer = resolve_callback::<ManagedApplyProjectRendererFn>(
            &self.runtime,
            engine_dll,
            play_type,
            "ApplyProjectRenderer",
        )?;
        Ok(ManagedPlayDispatcher {
            enter,
            begin_generation,
            begin_exit,
            exit,
            free,
            apply_project_renderer: Some(apply_project_renderer),
        })
    }
}
