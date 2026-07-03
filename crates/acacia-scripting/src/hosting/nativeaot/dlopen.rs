use std::path::Path;

use super::{
    ManagedInitFn, ManagedVersionFn, NativeAotRuntime, RegisterPluginLibraryFn,
    UnregisterPluginLibraryFn,
};
use crate::data_dispatch::{DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
    OnAwakeFn, OnCollisionFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnFixedUpdateFn,
    OnLateUpdateFn, OnStartFn, OnSyncFromEcsFn, OnSyncToEcsFn, OnTriggerFn, OnUpdateFn,
    ScriptFrameFn, SwapEventsFn,
};
use crate::hosting::runtime::ScriptingError;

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
            libloading::Library::new(lib_path).map_err(|e| ScriptingError::FunctionNotFound {
                type_name: lib_path.display().to_string(),
                method_name: format!("library load: {}", e),
            })?
        };

        // Safety: We trust that the NativeAOT library exports these symbols
        // with the correct signatures as defined by [UnmanagedCallersOnly].
        let init: ManagedInitFn = unsafe {
            *library.get(b"acacia_managed_init\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "NativeEntry".to_owned(),
                    method_name: format!("acacia_managed_init: {}", e),
                }
            })?
        };

        let version: ManagedVersionFn = unsafe {
            *library.get(b"acacia_managed_version\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "NativeEntry".to_owned(),
                    method_name: format!("acacia_managed_version: {}", e),
                }
            })?
        };

        let on_start: OnStartFn = unsafe {
            *library
                .get(b"managed_on_start\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_start: {}", e),
                })?
        };

        let on_update: OnUpdateFn = unsafe {
            *library
                .get(b"managed_on_update\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_update: {}", e),
                })?
        };

        let on_fixed_update: OnFixedUpdateFn = unsafe {
            *library.get(b"managed_on_fixed_update\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_fixed_update: {}", e),
                }
            })?
        };

        let on_late_update: OnLateUpdateFn = unsafe {
            *library.get(b"managed_on_late_update\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_late_update: {}", e),
                }
            })?
        };

        let on_destroy: OnDestroyFn = unsafe {
            *library
                .get(b"managed_on_destroy\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_destroy: {}", e),
                })?
        };

        let on_awake: OnAwakeFn = unsafe {
            *library
                .get(b"managed_on_awake\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_awake: {}", e),
                })?
        };

        let begin_script_frame: ScriptFrameFn = unsafe {
            *library.get(b"managed_begin_script_frame\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_begin_script_frame: {}", e),
                }
            })?
        };

        let end_script_frame: ScriptFrameFn = unsafe {
            *library.get(b"managed_end_script_frame\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_end_script_frame: {}", e),
                }
            })?
        };

        let on_enable: OnEnableFn = unsafe {
            *library
                .get(b"managed_on_enable\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_enable: {}", e),
                })?
        };

        let on_disable: OnDisableFn = unsafe {
            *library
                .get(b"managed_on_disable\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_disable: {}", e),
                })?
        };

        let on_collision: OnCollisionFn = unsafe {
            *library.get(b"managed_on_collision\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_collision: {}", e),
                }
            })?
        };

        let on_trigger: OnTriggerFn = unsafe {
            *library
                .get(b"managed_on_trigger\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_on_trigger: {}", e),
                })?
        };

        let on_sync_from_ecs: OnSyncFromEcsFn = unsafe {
            *library.get(b"managed_sync_from_ecs\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_sync_from_ecs: {}", e),
                }
            })?
        };

        let on_sync_to_ecs: OnSyncToEcsFn = unsafe {
            *library.get(b"managed_sync_to_ecs\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_sync_to_ecs: {}", e),
                }
            })?
        };

        let swap_events: SwapEventsFn = unsafe {
            *library.get(b"managed_swap_events\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_swap_events: {}", e),
                }
            })?
        };

        let data_load: DataLoadFn = unsafe {
            *library
                .get(b"managed_data_load\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "DataBridge".to_owned(),
                    method_name: format!("managed_data_load: {}", e),
                })?
        };

        let data_evict: DataEvictFn = unsafe {
            *library
                .get(b"managed_data_evict\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "DataBridge".to_owned(),
                    method_name: format!("managed_data_evict: {}", e),
                })?
        };

        let data_reload: DataReloadFn = unsafe {
            *library.get(b"managed_data_reload\0").map_err(|e| {
                ScriptingError::FunctionNotFound {
                    type_name: "DataBridge".to_owned(),
                    method_name: format!("managed_data_reload: {}", e),
                }
            })?
        };

        let play_enter: ManagedPlayEnterFn = unsafe {
            *library
                .get(b"managed_play_enter\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "PlayModeRuntime".to_owned(),
                    method_name: format!("managed_play_enter: {}", e),
                })?
        };

        let play_exit: ManagedPlayExitFn = unsafe {
            *library
                .get(b"managed_play_exit\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "PlayModeRuntime".to_owned(),
                    method_name: format!("managed_play_exit: {}", e),
                })?
        };

        let play_free: ManagedPlayFreeFn = unsafe {
            *library
                .get(b"managed_play_free\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "PlayModeRuntime".to_owned(),
                    method_name: format!("managed_play_free: {}", e),
                })?
        };

        let apply_project_renderer: ManagedApplyProjectRendererFn = unsafe {
            *library
                .get(b"managed_apply_project_renderer\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "PlayModeRuntime".to_owned(),
                    method_name: format!("managed_apply_project_renderer: {}", e),
                })?
        };

        let register_plugin_library: RegisterPluginLibraryFn = unsafe {
            *library
                .get(b"managed_register_plugin_library\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_register_plugin_library: {}", e),
                })?
        };

        let unregister_plugin_library: UnregisterPluginLibraryFn = unsafe {
            *library
                .get(b"managed_unregister_plugin_library\0")
                .map_err(|e| ScriptingError::FunctionNotFound {
                    type_name: "ScriptBridge".to_owned(),
                    method_name: format!("managed_unregister_plugin_library: {}", e),
                })?
        };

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
            on_collision,
            on_trigger,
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
