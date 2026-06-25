#[cfg(not(target_os = "ios"))]
use std::path::Path;

use super::runtime::ScriptingError;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn, OnAwakeFn, OnCollisionFn, OnDestroyFn, OnDisableFn, OnEnableFn,
    OnFixedUpdateFn, OnLateUpdateFn, OnStartFn, OnSyncFromEcsFn, OnSyncToEcsFn, OnTriggerFn,
    OnUpdateFn, ScriptDispatcher, ScriptFrameFn, SwapEventsFn,
};

/// Function pointer type for the NativeAOT managed init entry point.
pub type ManagedInitFn = unsafe extern "C" fn() -> i32;
pub type ManagedVersionFn = unsafe extern "C" fn() -> i32;

/// Function pointer types for the managed native-plugin library registration
/// entry points. `nint` maps to a raw pointer and `int` to `i32`.
pub type RegisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);
pub type UnregisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32);

/// A NativeAOT runtime. On most targets it is loaded from a pre-compiled shared
/// library; on iOS, where `dlopen` of an app-private library is not available,
/// it is bound to the managed archive statically linked into the app binary.
pub struct NativeAotRuntime {
    /// Keeps the loaded shared library mapped for the lifetime of the runtime.
    /// iOS links the managed runtime into the executable, so there is no
    /// library handle to retain there.
    #[cfg(not(target_os = "ios"))]
    _library: libloading::Library,
    pub init: ManagedInitFn,
    pub version: ManagedVersionFn,
    pub on_start: OnStartFn,
    pub on_update: OnUpdateFn,
    pub on_fixed_update: OnFixedUpdateFn,
    pub on_late_update: OnLateUpdateFn,
    pub on_destroy: OnDestroyFn,
    pub on_awake: OnAwakeFn,
    pub begin_script_frame: ScriptFrameFn,
    pub end_script_frame: ScriptFrameFn,
    pub on_enable: OnEnableFn,
    pub on_disable: OnDisableFn,
    pub on_collision: OnCollisionFn,
    pub on_trigger: OnTriggerFn,
    pub on_sync_from_ecs: OnSyncFromEcsFn,
    pub on_sync_to_ecs: OnSyncToEcsFn,
    pub swap_events: SwapEventsFn,
    pub data_load: DataLoadFn,
    pub data_evict: DataEvictFn,
    pub data_reload: DataReloadFn,
    pub play_enter: ManagedPlayEnterFn,
    pub play_exit: ManagedPlayExitFn,
    pub play_free: ManagedPlayFreeFn,
    pub apply_project_renderer: Option<ManagedApplyProjectRendererFn>,
    pub register_plugin_library: Option<RegisterPluginLibraryFn>,
    pub unregister_plugin_library: Option<UnregisterPluginLibraryFn>,
}

impl NativeAotRuntime {
    /// Load a NativeAOT-compiled shared library and resolve its entry points.
    #[cfg(not(target_os = "ios"))]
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

    /// Bind to the NativeAOT managed runtime that is statically linked into the
    /// app binary. iOS cannot `dlopen` an app-private library, so the managed
    /// archive (`GameAssembly.a`) is force-loaded into the executable at build
    /// time and its `[UnmanagedCallersOnly]` exports become ordinary linked
    /// symbols. Reference them directly instead of resolving via `dlsym`.
    ///
    /// The iOS app link fails unless the managed archive is present, so reaching
    /// this code path implies every symbol below is resolved to a real address.
    #[cfg(target_os = "ios")]
    pub fn from_static() -> Result<Self, ScriptingError> {
        // Lifecycle symbols provided at link time by the force-loaded managed
        // archive. Unlike the optional `dlsym` resolution, a missing symbol here
        // surfaces as a link error rather than a silent `None`.
        //
        // The native-plugin registration hooks are deliberately NOT bound on
        // iOS: the platform performs no `dlopen`-based plugin loading, so
        // NativeAOT trims `managed_{,un}register_plugin_library` from the iOS
        // runtime build. Referencing them would leave the final app link with
        // undefined symbols. They stay `None` -- exactly the state the `dlopen`
        // loader produces when a managed build omits the pair.
        extern "C" {
            fn acacia_managed_init();
            fn acacia_managed_version();
            fn managed_on_start();
            fn managed_on_update();
            fn managed_on_fixed_update();
            fn managed_on_late_update();
            fn managed_on_destroy();
            fn managed_on_awake();
            fn managed_begin_script_frame();
            fn managed_end_script_frame();
            fn managed_on_enable();
            fn managed_on_disable();
            fn managed_on_collision();
            fn managed_on_trigger();
            fn managed_sync_from_ecs();
            fn managed_sync_to_ecs();
            fn managed_swap_events();
            fn managed_data_load();
            fn managed_data_evict();
            fn managed_data_reload();
            fn managed_play_enter();
            fn managed_play_exit();
            fn managed_play_free();
            fn managed_apply_project_renderer();
        }

        // Reinterpret each linked symbol as its typed function-pointer alias.
        // The `as` cast coerces the zero-sized fn item to a pointer, and
        // `transmute` retypes it to the alias (a same-size fn pointer; the size
        // equality is checked at compile time).
        macro_rules! bind {
            ($sym:ident as $ty:ty) => {
                std::mem::transmute::<unsafe extern "C" fn(), $ty>($sym as unsafe extern "C" fn())
            };
        }

        // Safety: every managed export uses the C ABI described by its alias —
        // the same contract the `dlopen` loader resolves against — so the
        // reinterpretation is sound, and the linker guarantees non-null
        // addresses.
        unsafe {
            Ok(Self {
                init: bind!(acacia_managed_init as ManagedInitFn),
                version: bind!(acacia_managed_version as ManagedVersionFn),
                on_start: bind!(managed_on_start as OnStartFn),
                on_update: bind!(managed_on_update as OnUpdateFn),
                on_fixed_update: bind!(managed_on_fixed_update as OnFixedUpdateFn),
                on_late_update: bind!(managed_on_late_update as OnLateUpdateFn),
                on_destroy: bind!(managed_on_destroy as OnDestroyFn),
                on_awake: bind!(managed_on_awake as OnAwakeFn),
                begin_script_frame: bind!(managed_begin_script_frame as ScriptFrameFn),
                end_script_frame: bind!(managed_end_script_frame as ScriptFrameFn),
                on_enable: bind!(managed_on_enable as OnEnableFn),
                on_disable: bind!(managed_on_disable as OnDisableFn),
                on_collision: bind!(managed_on_collision as OnCollisionFn),
                on_trigger: bind!(managed_on_trigger as OnTriggerFn),
                on_sync_from_ecs: bind!(managed_sync_from_ecs as OnSyncFromEcsFn),
                on_sync_to_ecs: bind!(managed_sync_to_ecs as OnSyncToEcsFn),
                swap_events: bind!(managed_swap_events as SwapEventsFn),
                data_load: bind!(managed_data_load as DataLoadFn),
                data_evict: bind!(managed_data_evict as DataEvictFn),
                data_reload: bind!(managed_data_reload as DataReloadFn),
                play_enter: bind!(managed_play_enter as ManagedPlayEnterFn),
                play_exit: bind!(managed_play_exit as ManagedPlayExitFn),
                play_free: bind!(managed_play_free as ManagedPlayFreeFn),
                // The startup project-renderer merge is a `[UnmanagedCallersOnly]`
                // export in the same managed class as the play-lifecycle hooks
                // above, so the force-loaded iOS archive always provides it.
                apply_project_renderer: Some(bind!(
                    managed_apply_project_renderer as ManagedApplyProjectRendererFn
                )),
                // No dynamic native-plugin loading on iOS -- see the note above.
                register_plugin_library: None,
                unregister_plugin_library: None,
            })
        }
    }

    /// Return the managed plugin-library registration hooks resolved at load
    /// time. Both are `None` only on platforms without dynamic plugin loading.
    pub fn plugin_library_hooks(
        &self,
    ) -> (
        Option<RegisterPluginLibraryFn>,
        Option<UnregisterPluginLibraryFn>,
    ) {
        (self.register_plugin_library, self.unregister_plugin_library)
    }

    pub fn play_dispatcher(&self) -> ManagedPlayDispatcher {
        ManagedPlayDispatcher {
            enter: self.play_enter,
            exit: Some(self.play_exit),
            free: self.play_free,
            apply_project_renderer: self.apply_project_renderer,
        }
    }

    /// Call the managed init function and return a populated ScriptDispatcher.
    /// Returns Err if init returns non-zero.
    pub fn initialize(&self) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        // Safety: The function pointer was resolved from a valid NativeAOT build.
        let rc = unsafe { (self.init)() };
        if rc != 0 {
            return Err(ScriptingError::LoadFailed(rc));
        }
        Ok((
            ScriptDispatcher {
                on_start: Some(self.on_start),
                on_update: Some(self.on_update),
                on_fixed_update: Some(self.on_fixed_update),
                on_late_update: Some(self.on_late_update),
                on_destroy: Some(self.on_destroy),
                on_awake: Some(self.on_awake),
                begin_script_frame: Some(self.begin_script_frame),
                end_script_frame: Some(self.end_script_frame),
                on_enable: Some(self.on_enable),
                on_disable: Some(self.on_disable),
                on_collision: Some(self.on_collision),
                on_trigger: Some(self.on_trigger),
                on_sync_from_ecs: Some(self.on_sync_from_ecs),
                on_sync_to_ecs: Some(self.on_sync_to_ecs),
                swap_events: Some(self.swap_events),
                ..ScriptDispatcher::new()
            },
            DataDispatcher {
                load: Some(self.data_load),
                evict: Some(self.data_evict),
                reload: Some(self.data_reload),
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn mock_start(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_update(_gc: u64, _e: u64, _dt: f32) {}
    unsafe extern "C" fn mock_fixed_update(_gc: u64, _e: u64, _fdt: f32) {}
    unsafe extern "C" fn mock_late_update(_gc: u64, _e: u64, _dt: f32) {}
    unsafe extern "C" fn mock_destroy(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_awake(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_script_frame() {}
    unsafe extern "C" fn mock_enable(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_disable(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_collision(
        _gc: u64,
        _e: u64,
        _other: u64,
        _kind: u8,
        _contacts: *const u8,
        _len: i32,
        _impulse: f32,
    ) {
    }
    unsafe extern "C" fn mock_trigger(_gc: u64, _e: u64, _other: u64, _kind: u8) {}
    unsafe extern "C" fn mock_sync_from(_gc: u64, _ptr: *const u8, _sz: u32) {}
    unsafe extern "C" fn mock_sync_to(_gc: u64, _ptr: *mut u8, _sz: u32) {}

    #[test]
    fn dispatcher_from_mock_ptrs_all_some() {
        let d = ScriptDispatcher {
            on_start: Some(mock_start),
            on_update: Some(mock_update),
            on_fixed_update: Some(mock_fixed_update),
            on_late_update: Some(mock_late_update),
            on_destroy: Some(mock_destroy),
            on_awake: Some(mock_awake),
            begin_script_frame: Some(mock_script_frame),
            end_script_frame: Some(mock_script_frame),
            on_enable: Some(mock_enable),
            on_disable: Some(mock_disable),
            on_collision: Some(mock_collision),
            on_trigger: Some(mock_trigger),
            on_sync_from_ecs: Some(mock_sync_from),
            on_sync_to_ecs: Some(mock_sync_to),
            ..ScriptDispatcher::new()
        };
        assert!(d.on_start.is_some());
        assert!(d.on_update.is_some());
        assert!(d.on_fixed_update.is_some());
        assert!(d.on_late_update.is_some());
        assert!(d.on_destroy.is_some());
        assert!(d.on_awake.is_some());
        assert!(d.begin_script_frame.is_some());
        assert!(d.end_script_frame.is_some());
        assert!(d.on_enable.is_some());
        assert!(d.on_disable.is_some());
        assert!(d.on_collision.is_some());
        assert!(d.on_trigger.is_some());
        assert!(d.on_sync_from_ecs.is_some());
        assert!(d.on_sync_to_ecs.is_some());
    }

    #[test]
    #[cfg(feature = "dotnet")]
    fn nativeaot_load_nonexistent_returns_err() {
        use std::path::Path;
        let result = NativeAotRuntime::load(Path::new("/nonexistent/does_not_exist.dylib"));
        assert!(result.is_err());
    }
}
