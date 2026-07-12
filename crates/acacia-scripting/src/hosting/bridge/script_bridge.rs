use std::path::Path;

use super::callback::{require_managed_abi_version, resolve_callback};
use super::CoreClrHost;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    DispatchBatchFn, OnAwakeFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnReferencesCollectedFn,
    ScriptDispatcher, ScriptFrameFn, SwapEventsFn,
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
    require_managed_abi_version(
        runtime,
        engine_dll,
        "Acacia.Engine.NativeEntry, Acacia.Engine",
        "GetVersion",
    )?;

    let bridge_type = "Acacia.Engine.ScriptBridge, Acacia.Engine";

    let dispatch_batch =
        resolve_callback::<DispatchBatchFn>(runtime, engine_dll, bridge_type, "DispatchBatch")?;
    let on_destroy =
        resolve_callback::<OnDestroyFn>(runtime, engine_dll, bridge_type, "OnDestroy")?;
    let on_references_collected = resolve_callback::<OnReferencesCollectedFn>(
        runtime,
        engine_dll,
        bridge_type,
        "OnReferencesCollected",
    )?;
    let on_awake = resolve_callback::<OnAwakeFn>(runtime, engine_dll, bridge_type, "OnAwake")?;
    let begin_script_frame =
        resolve_callback::<ScriptFrameFn>(runtime, engine_dll, bridge_type, "BeginScriptFrame")?;
    let end_script_frame =
        resolve_callback::<ScriptFrameFn>(runtime, engine_dll, bridge_type, "EndScriptFrame")?;
    let on_enable = resolve_callback::<OnEnableFn>(runtime, engine_dll, bridge_type, "OnEnable")?;
    let on_disable =
        resolve_callback::<OnDisableFn>(runtime, engine_dll, bridge_type, "OnDisable")?;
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
            dispatch_batch: Some(dispatch_batch),
            on_destroy: Some(on_destroy),
            on_references_collected: Some(on_references_collected),
            on_awake: Some(on_awake),
            on_enable: Some(on_enable),
            on_disable: Some(on_disable),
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
