use std::ffi::c_void;
use std::path::Path;

use super::hostfxr::{discover_hostfxr, Hostfxr};
use super::runtime::{CoreClrRuntime, ScriptingError};
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn, OnAwakeFn, OnCollisionFn, OnDestroyFn, OnDisableFn, OnEnableFn,
    OnFixedUpdateFn, OnLateUpdateFn, OnStartFn, OnSyncFromEcsFn, OnSyncToEcsFn, OnTriggerFn,
    OnUpdateFn, ScriptDispatcher, ScriptFrameFn, SwapEventsFn,
};

type ManagedBootstrapFn = unsafe extern "C" fn() -> i32;
type ManagedInitializeGameplayAssemblyFn =
    unsafe extern "C" fn(assembly_path_ptr: *const u8, assembly_path_len: i32) -> i32;
type ManagedShutdownGameplayAssemblyFn = unsafe extern "C" fn() -> i32;

/// Owns the CoreCLR host objects that keep managed function pointers valid.
pub struct CoreClrHost {
    _hostfxr: Hostfxr,
    runtime: CoreClrRuntime,
}

impl CoreClrHost {
    pub fn init(runtime_config: &Path) -> Result<Self, ScriptingError> {
        // Enable hot-reload metadata updates in dev mode.
        // Safety: single-threaded at this point; no other thread reads this env var.
        unsafe { std::env::set_var("DOTNET_MODIFIABLE_ASSEMBLIES", "debug") };

        // Prefer a `libhostfxr` bundled next to the runtime config (a
        // self-contained desktop release) so a shipped game hosts through its
        // own bundled CoreCLR rather than whatever runtime is installed on the
        // player's machine. Falls back to a host-installed runtime when no
        // bundled host is present (the framework-dependent dev/editor layout).
        let hostfxr_path = discover_hostfxr(runtime_config.parent())?;
        let hostfxr = Hostfxr::load(&hostfxr_path)?;
        let runtime = CoreClrRuntime::init(&hostfxr, runtime_config)?;
        Ok(Self {
            _hostfxr: hostfxr,
            runtime,
        })
    }

    /// Borrow the underlying runtime to resolve ad-hoc function pointers without
    /// re-initializing CoreCLR (which can only be started once per process).
    pub fn runtime(&self) -> &CoreClrRuntime {
        &self.runtime
    }

    pub fn resolve_dispatchers(
        &self,
        engine_dll: &Path,
    ) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        resolve_dispatchers(&self.runtime, engine_dll)
    }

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

    pub fn resolve_project_dispatchers(
        &self,
        assembly: &Path,
        assembly_stem: &str,
    ) -> Result<(ScriptDispatcher, DataDispatcher, ManagedPlayDispatcher), ScriptingError> {
        let bootstrap_type = format!("Acacia.Engine.GeneratedRuntimeBootstrap, {assembly_stem}");

        let on_awake = resolve_callback::<OnAwakeFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnAwake",
        )?;
        let begin_script_frame = resolve_callback::<ScriptFrameFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeBeginScriptFrame",
        )?;
        let end_script_frame = resolve_callback::<ScriptFrameFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeEndScriptFrame",
        )?;
        let on_enable = resolve_callback::<OnEnableFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnEnable",
        )?;
        let on_disable = resolve_callback::<OnDisableFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnDisable",
        )?;
        let on_start = resolve_callback::<OnStartFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnStart",
        )?;
        let on_update = resolve_callback::<OnUpdateFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnUpdate",
        )?;
        let on_fixed_update = resolve_callback::<OnFixedUpdateFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnFixedUpdate",
        )?;
        let on_late_update = resolve_callback::<OnLateUpdateFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnLateUpdate",
        )?;
        let on_destroy = resolve_callback::<OnDestroyFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnDestroy",
        )?;
        let on_collision = resolve_callback::<OnCollisionFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnCollision",
        )?;
        let on_trigger = resolve_callback::<OnTriggerFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnTrigger",
        )?;
        let on_sync_to_ecs = resolve_callback::<OnSyncToEcsFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeSyncToEcs",
        )?;
        let on_sync_from_ecs = resolve_callback::<OnSyncFromEcsFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeSyncFromEcs",
        )?;
        let swap_events = resolve_callback::<SwapEventsFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeSwapEvents",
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
                on_start: Some(on_start),
                on_update: Some(on_update),
                on_fixed_update: Some(on_fixed_update),
                on_late_update: Some(on_late_update),
                on_destroy: Some(on_destroy),
                on_awake: Some(on_awake),
                on_enable: Some(on_enable),
                on_disable: Some(on_disable),
                on_collision: Some(on_collision),
                on_trigger: Some(on_trigger),
                on_sync_from_ecs: Some(on_sync_from_ecs),
                on_sync_to_ecs: Some(on_sync_to_ecs),
                swap_events: Some(swap_events),
                begin_script_frame: Some(begin_script_frame),
                end_script_frame: Some(end_script_frame),
            },
            DataDispatcher {
                load: Some(data_load),
                evict: Some(data_evict),
                reload: Some(data_reload),
            },
            ManagedPlayDispatcher {
                enter: play_enter,
                exit: Some(play_exit),
                free: play_free,
                apply_project_renderer: Some(apply_project_renderer),
            },
        ))
    }

    pub fn initialize_project_assembly(&self, assembly: &Path) -> Result<(), ScriptingError> {
        let assembly_stem = assembly
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        let bootstrap_type = format!("Acacia.Engine.GeneratedRuntimeBootstrap, {assembly_stem}");
        let init = resolve_callback::<ManagedBootstrapFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "InitializeForAcaciaHost",
        )?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedBootstrapFn signature.
        let rc = unsafe { init() };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }

    pub fn initialize_gameplay_assembly(
        &self,
        engine_dll: &Path,
        assembly: &Path,
    ) -> Result<(), ScriptingError> {
        let init = resolve_callback::<ManagedInitializeGameplayAssemblyFn>(
            &self.runtime,
            engine_dll,
            "Acacia.Engine.ReloadBridge, Acacia.Engine",
            "InitializeGameplayAssembly",
        )?;
        let assembly_path = assembly
            .to_str()
            .ok_or_else(|| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        let bytes = assembly_path.as_bytes();
        let len = i32::try_from(bytes.len())
            .map_err(|_| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedInitializeGameplayAssemblyFn signature.
        let rc = unsafe { init(bytes.as_ptr(), len) };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }

    pub fn shutdown_gameplay_assembly(&self, engine_dll: &Path) -> Result<(), ScriptingError> {
        let shutdown = resolve_callback::<ManagedShutdownGameplayAssemblyFn>(
            &self.runtime,
            engine_dll,
            "Acacia.Engine.ReloadBridge, Acacia.Engine",
            "ShutdownGameplayAssembly",
        )?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedShutdownGameplayAssemblyFn signature.
        let rc = unsafe { shutdown() };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }
}

/// Initialize the .NET runtime and resolve all managed callback function pointers.
///
/// `engine_dll` is the path to the compiled `Acacia.Engine.dll`.
/// `runtime_config` is the path to the `runtimeconfig.json` that governs the
/// CLR version and framework references.
pub fn init_managed_runtime(
    engine_dll: &Path,
    runtime_config: &Path,
) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
    let host = CoreClrHost::init(runtime_config)?;
    host.resolve_dispatchers(engine_dll)
}

fn resolve_dispatchers(
    runtime: &CoreClrRuntime,
    engine_dll: &Path,
) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
    let bridge_type = "Acacia.Engine.ScriptBridge, Acacia.Engine";

    let on_start = resolve_callback::<OnStartFn>(runtime, engine_dll, bridge_type, "OnStart")?;
    let on_update = resolve_callback::<OnUpdateFn>(runtime, engine_dll, bridge_type, "OnUpdate")?;
    let on_fixed_update =
        resolve_callback::<OnFixedUpdateFn>(runtime, engine_dll, bridge_type, "OnFixedUpdate")?;
    let on_late_update =
        resolve_callback::<OnLateUpdateFn>(runtime, engine_dll, bridge_type, "OnLateUpdate")?;
    let on_destroy =
        resolve_callback::<OnDestroyFn>(runtime, engine_dll, bridge_type, "OnDestroy")?;
    let on_awake = resolve_callback::<OnAwakeFn>(runtime, engine_dll, bridge_type, "OnAwake")?;
    let begin_script_frame =
        resolve_callback::<ScriptFrameFn>(runtime, engine_dll, bridge_type, "BeginScriptFrame")?;
    let end_script_frame =
        resolve_callback::<ScriptFrameFn>(runtime, engine_dll, bridge_type, "EndScriptFrame")?;
    let on_enable = resolve_callback::<OnEnableFn>(runtime, engine_dll, bridge_type, "OnEnable")?;
    let on_disable =
        resolve_callback::<OnDisableFn>(runtime, engine_dll, bridge_type, "OnDisable")?;
    let on_sync_from_ecs =
        resolve_callback::<OnSyncFromEcsFn>(runtime, engine_dll, bridge_type, "SyncFromEcs")?;
    let on_sync_to_ecs =
        resolve_callback::<OnSyncToEcsFn>(runtime, engine_dll, bridge_type, "SyncToEcs")?;
    let swap_events =
        resolve_callback::<SwapEventsFn>(runtime, engine_dll, bridge_type, "SwapEvents")?;

    let data_bridge_type = "Acacia.Engine.DataBridge, Acacia.Engine";

    let load_data_asset =
        resolve_callback::<DataLoadFn>(runtime, engine_dll, data_bridge_type, "LoadDataAsset")?;
    let evict_data_asset =
        resolve_callback::<DataEvictFn>(runtime, engine_dll, data_bridge_type, "EvictDataAsset")?;
    let reload_data_asset =
        resolve_callback::<DataReloadFn>(runtime, engine_dll, data_bridge_type, "ReloadDataAsset")?;

    Ok((
        ScriptDispatcher {
            on_start: Some(on_start),
            on_update: Some(on_update),
            on_fixed_update: Some(on_fixed_update),
            on_late_update: Some(on_late_update),
            on_destroy: Some(on_destroy),
            on_awake: Some(on_awake),
            on_enable: Some(on_enable),
            on_disable: Some(on_disable),
            on_sync_from_ecs: Some(on_sync_from_ecs),
            on_sync_to_ecs: Some(on_sync_to_ecs),
            swap_events: Some(swap_events),
            begin_script_frame: Some(begin_script_frame),
            end_script_frame: Some(end_script_frame),
            ..ScriptDispatcher::new()
        },
        DataDispatcher {
            load: Some(load_data_asset),
            evict: Some(evict_data_asset),
            reload: Some(reload_data_asset),
        },
    ))
}

fn resolve_callback<T>(
    runtime: &CoreClrRuntime,
    assembly_path: &Path,
    type_name: &str,
    method_name: &str,
) -> Result<T, ScriptingError> {
    assert!(
        std::mem::size_of::<T>() == std::mem::size_of::<*mut c_void>(),
        "resolve_callback: size of T must equal size of *mut c_void (function pointer)"
    );
    let ptr = runtime
        .get_function_pointer(assembly_path, type_name, method_name)
        .map_err(|err| match err {
            ScriptingError::LoadFailed(code) => ScriptingError::FunctionNotFound {
                type_name: type_name.to_owned(),
                method_name: format!(
                    "{method_name}: load_assembly_and_get_function_pointer failed with code {code:#010x}"
                ),
            },
            other => other,
        })?;
    // Safety: ptr comes from get_function_pointer, which validates that the
    // managed method exists and has the [UnmanagedCallersOnly] attribute.
    // The assert above guarantees T is a function pointer type of the same size
    // as *mut c_void. The caller is responsible for ensuring T matches the
    // actual managed function signature.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
}
