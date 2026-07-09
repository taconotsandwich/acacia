use std::path::Path;

use super::callback::resolve_callback;
use super::CoreClrHost;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
#[cfg(feature = "acacia-physics2d")]
use crate::dispatch::OnCollision2DFn;
#[cfg(feature = "acacia-physics3d")]
use crate::dispatch::OnCollision3DFn;
#[cfg(feature = "acacia-physics2d")]
use crate::dispatch::OnTrigger2DFn;
#[cfg(feature = "acacia-physics3d")]
use crate::dispatch::OnTrigger3DFn;
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn, OnAwakeFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnFixedUpdateFn,
    OnLateUpdateFn, OnStartFn, OnSyncFromEcsFn, OnSyncToEcsFn, OnUpdateFn, ScriptDispatcher,
    ScriptFrameFn, SwapEventsFn,
};
use crate::hosting::runtime::ScriptingError;

impl CoreClrHost {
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
        #[cfg(feature = "acacia-physics3d")]
        let on_collision_3d = resolve_callback::<OnCollision3DFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnCollision3D",
        )?;
        #[cfg(feature = "acacia-physics3d")]
        let on_trigger_3d = resolve_callback::<OnTrigger3DFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnTrigger3D",
        )?;
        #[cfg(feature = "acacia-physics2d")]
        let on_collision_2d = resolve_callback::<OnCollision2DFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnCollision2D",
        )?;
        #[cfg(feature = "acacia-physics2d")]
        let on_trigger_2d = resolve_callback::<OnTrigger2DFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "NativeOnTrigger2D",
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
                #[cfg(feature = "acacia-physics3d")]
                on_collision_3d: Some(on_collision_3d),
                #[cfg(not(feature = "acacia-physics3d"))]
                on_collision_3d: None,
                #[cfg(feature = "acacia-physics3d")]
                on_trigger_3d: Some(on_trigger_3d),
                #[cfg(not(feature = "acacia-physics3d"))]
                on_trigger_3d: None,
                #[cfg(feature = "acacia-physics2d")]
                on_collision_2d: Some(on_collision_2d),
                #[cfg(not(feature = "acacia-physics2d"))]
                on_collision_2d: None,
                #[cfg(feature = "acacia-physics2d")]
                on_trigger_2d: Some(on_trigger_2d),
                #[cfg(not(feature = "acacia-physics2d"))]
                on_trigger_2d: None,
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
}
