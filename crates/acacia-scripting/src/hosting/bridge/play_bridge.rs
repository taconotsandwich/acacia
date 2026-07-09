use std::path::Path;

use super::callback::resolve_callback;
use super::CoreClrHost;
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn,
};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
    pub fn resolve_play_dispatcher(
        &self,
        engine_dll: &Path,
    ) -> Result<ManagedPlayDispatcher, ScriptingError> {
        let play_type = "Acacia.Engine.PlayModeRuntime, Acacia.Engine";
        let enter =
            resolve_callback::<ManagedPlayEnterFn>(&self.runtime, engine_dll, play_type, "Enter")?;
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
            exit: Some(exit),
            free,
            apply_project_renderer: Some(apply_project_renderer),
        })
    }
}
