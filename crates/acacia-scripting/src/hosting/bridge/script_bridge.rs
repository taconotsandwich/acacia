use std::path::Path;

use super::callback::resolve_callback;
use super::CoreClrHost;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    OnAwakeFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnFixedUpdateFn, OnLateUpdateFn, OnStartFn,
    OnSyncFromEcsFn, OnSyncToEcsFn, OnUpdateFn, ScriptDispatcher, ScriptFrameFn, SwapEventsFn,
};
use crate::hosting::runtime::{CoreClrRuntime, ScriptingError};

impl CoreClrHost {
    pub fn resolve_dispatchers(
        &self,
        engine_dll: &Path,
    ) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        resolve_dispatchers(&self.runtime, engine_dll)
    }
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
