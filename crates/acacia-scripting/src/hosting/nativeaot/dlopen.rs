use std::path::Path;

use acacia_dylib::DynamicLibrary;

use super::{
    ManagedInitFn, ManagedVersionFn, NativeAotRuntime, RegisterPluginLibraryFn,
    UnregisterPluginLibraryFn,
};
use crate::data_dispatch::{DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
    OnAwakeFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnFixedUpdateFn, OnLateUpdateFn, OnStartFn,
    OnSyncFromEcsFn, OnSyncToEcsFn, OnUpdateFn, ScriptFrameFn, SwapEventsFn,
};
#[cfg(feature = "acacia-physics2d")]
use crate::dispatch::{OnCollision2DFn, OnTrigger2DFn};
#[cfg(feature = "acacia-physics3d")]
use crate::dispatch::{OnCollision3DFn, OnTrigger3DFn};
use crate::hosting::runtime::ScriptingError;

fn load_symbol<T: Copy>(
    library: &DynamicLibrary,
    symbol: &'static [u8],
    type_name: &str,
    method_name: &str,
) -> Result<T, ScriptingError> {
    unsafe { library.symbol_value(symbol) }.map_err(|e| ScriptingError::FunctionNotFound {
        type_name: type_name.to_owned(),
        method_name: format!("{method_name}: {}", acacia_dylib::format_error_chain(&e)),
    })
}

impl NativeAotRuntime {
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

        // Safety: Loading a shared library is inherently unsafe. The caller
        // must ensure the library is a valid NativeAOT build output.
        let library = unsafe {
            DynamicLibrary::load(lib_path).map_err(|e| ScriptingError::FunctionNotFound {
                type_name: lib_path.display().to_string(),
                method_name: format!("library load: {}", acacia_dylib::format_error_chain(&e)),
            })?
        };

        let init = load_symbol::<ManagedInitFn>(
            &library,
            b"acacia_managed_init\0",
            "NativeEntry",
            "acacia_managed_init",
        )?;
        let version = load_symbol::<ManagedVersionFn>(
            &library,
            b"acacia_managed_version\0",
            "NativeEntry",
            "acacia_managed_version",
        )?;
        let on_start = load_symbol::<OnStartFn>(
            &library,
            b"managed_on_start\0",
            "ScriptBridge",
            "managed_on_start",
        )?;
        let on_update = load_symbol::<OnUpdateFn>(
            &library,
            b"managed_on_update\0",
            "ScriptBridge",
            "managed_on_update",
        )?;
        let on_fixed_update = load_symbol::<OnFixedUpdateFn>(
            &library,
            b"managed_on_fixed_update\0",
            "ScriptBridge",
            "managed_on_fixed_update",
        )?;
        let on_late_update = load_symbol::<OnLateUpdateFn>(
            &library,
            b"managed_on_late_update\0",
            "ScriptBridge",
            "managed_on_late_update",
        )?;
        let on_destroy = load_symbol::<OnDestroyFn>(
            &library,
            b"managed_on_destroy\0",
            "ScriptBridge",
            "managed_on_destroy",
        )?;
        let on_awake = load_symbol::<OnAwakeFn>(
            &library,
            b"managed_on_awake\0",
            "ScriptBridge",
            "managed_on_awake",
        )?;
        let begin_script_frame = load_symbol::<ScriptFrameFn>(
            &library,
            b"managed_begin_script_frame\0",
            "ScriptBridge",
            "managed_begin_script_frame",
        )?;
        let end_script_frame = load_symbol::<ScriptFrameFn>(
            &library,
            b"managed_end_script_frame\0",
            "ScriptBridge",
            "managed_end_script_frame",
        )?;
        let on_enable = load_symbol::<OnEnableFn>(
            &library,
            b"managed_on_enable\0",
            "ScriptBridge",
            "managed_on_enable",
        )?;
        let on_disable = load_symbol::<OnDisableFn>(
            &library,
            b"managed_on_disable\0",
            "ScriptBridge",
            "managed_on_disable",
        )?;
        #[cfg(feature = "acacia-physics3d")]
        let on_collision_3d = Some(load_symbol::<OnCollision3DFn>(
            &library,
            b"managed_on_collision_3d\0",
            "ScriptBridge",
            "managed_on_collision_3d",
        )?);
        #[cfg(not(feature = "acacia-physics3d"))]
        let on_collision_3d = None;
        #[cfg(feature = "acacia-physics3d")]
        let on_trigger_3d = Some(load_symbol::<OnTrigger3DFn>(
            &library,
            b"managed_on_trigger_3d\0",
            "ScriptBridge",
            "managed_on_trigger_3d",
        )?);
        #[cfg(not(feature = "acacia-physics3d"))]
        let on_trigger_3d = None;
        #[cfg(feature = "acacia-physics2d")]
        let on_collision_2d = Some(load_symbol::<OnCollision2DFn>(
            &library,
            b"managed_on_collision_2d\0",
            "ScriptBridge",
            "managed_on_collision_2d",
        )?);
        #[cfg(not(feature = "acacia-physics2d"))]
        let on_collision_2d = None;
        #[cfg(feature = "acacia-physics2d")]
        let on_trigger_2d = Some(load_symbol::<OnTrigger2DFn>(
            &library,
            b"managed_on_trigger_2d\0",
            "ScriptBridge",
            "managed_on_trigger_2d",
        )?);
        #[cfg(not(feature = "acacia-physics2d"))]
        let on_trigger_2d = None;
        let on_sync_from_ecs = load_symbol::<OnSyncFromEcsFn>(
            &library,
            b"managed_sync_from_ecs\0",
            "ScriptBridge",
            "managed_sync_from_ecs",
        )?;
        let on_sync_to_ecs = load_symbol::<OnSyncToEcsFn>(
            &library,
            b"managed_sync_to_ecs\0",
            "ScriptBridge",
            "managed_sync_to_ecs",
        )?;
        let swap_events = load_symbol::<SwapEventsFn>(
            &library,
            b"managed_swap_events\0",
            "ScriptBridge",
            "managed_swap_events",
        )?;
        let data_load = load_symbol::<DataLoadFn>(
            &library,
            b"managed_data_load\0",
            "DataBridge",
            "managed_data_load",
        )?;
        let data_evict = load_symbol::<DataEvictFn>(
            &library,
            b"managed_data_evict\0",
            "DataBridge",
            "managed_data_evict",
        )?;
        let data_reload = load_symbol::<DataReloadFn>(
            &library,
            b"managed_data_reload\0",
            "DataBridge",
            "managed_data_reload",
        )?;
        let play_enter = load_symbol::<ManagedPlayEnterFn>(
            &library,
            b"managed_play_enter\0",
            "PlayModeRuntime",
            "managed_play_enter",
        )?;
        let play_exit = load_symbol::<ManagedPlayExitFn>(
            &library,
            b"managed_play_exit\0",
            "PlayModeRuntime",
            "managed_play_exit",
        )?;
        let play_free = load_symbol::<ManagedPlayFreeFn>(
            &library,
            b"managed_play_free\0",
            "PlayModeRuntime",
            "managed_play_free",
        )?;
        let apply_project_renderer = load_symbol::<ManagedApplyProjectRendererFn>(
            &library,
            b"managed_apply_project_renderer\0",
            "PlayModeRuntime",
            "managed_apply_project_renderer",
        )?;
        let register_plugin_library = load_symbol::<RegisterPluginLibraryFn>(
            &library,
            b"managed_register_plugin_library\0",
            "ScriptBridge",
            "managed_register_plugin_library",
        )?;
        let unregister_plugin_library = load_symbol::<UnregisterPluginLibraryFn>(
            &library,
            b"managed_unregister_plugin_library\0",
            "ScriptBridge",
            "managed_unregister_plugin_library",
        )?;

        Ok(Self {
            _library: library,
            init,
            version,
            on_start,
            on_update,
            on_fixed_update,
            on_late_update,
            on_destroy,
            on_awake,
            begin_script_frame,
            end_script_frame,
            on_enable,
            on_disable,
            on_collision_3d,
            on_trigger_3d,
            on_collision_2d,
            on_trigger_2d,
            on_sync_from_ecs,
            on_sync_to_ecs,
            swap_events,
            data_load,
            data_evict,
            data_reload,
            play_enter,
            play_exit,
            play_free,
            apply_project_renderer: Some(apply_project_renderer),
            register_plugin_library: Some(register_plugin_library),
            unregister_plugin_library: Some(unregister_plugin_library),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "dotnet")]
    fn nativeaot_load_nonexistent_returns_err() {
        use std::path::Path;
        let result = NativeAotRuntime::load(Path::new("/nonexistent/does_not_exist.dylib"));
        assert!(result.is_err());
    }
}
