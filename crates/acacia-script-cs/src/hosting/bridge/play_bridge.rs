use std::path::Path;

use super::CoreClrHost;
use super::callback::{require_managed_abi, resolve_callback};
use super::managed_types;
use crate::dispatch::{
    ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn, ManagedPlayDispatcher,
    ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
};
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
        Ok(ManagedPlayDispatcher {
            enter,
            begin_generation,
            begin_exit,
            exit,
            free,
        })
    }
}
