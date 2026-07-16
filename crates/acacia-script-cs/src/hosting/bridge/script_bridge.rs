use std::path::Path;

use super::callback::{require_managed_abi_version, resolve_callback};
use super::CoreClrHost;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{ManagedScriptDispatchPacketFn, ScriptDispatcher};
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

    let dispatch_packet = resolve_callback::<ManagedScriptDispatchPacketFn>(
        runtime,
        engine_dll,
        bridge_type,
        "DispatchPacket",
    )?;

    let data_bridge_type = "Acacia.Engine.DataBridge, Acacia.Engine";

    let load_data_asset =
        resolve_callback::<DataLoadFn>(runtime, engine_dll, data_bridge_type, "LoadDataAsset")?;
    let evict_data_asset =
        resolve_callback::<DataEvictFn>(runtime, engine_dll, data_bridge_type, "EvictDataAsset")?;
    let reload_data_asset =
        resolve_callback::<DataReloadFn>(runtime, engine_dll, data_bridge_type, "ReloadDataAsset")?;

    Ok((
        ScriptDispatcher {
            dispatch_packet: Some(dispatch_packet),
            ..ScriptDispatcher::new()
        },
        DataDispatcher {
            load: Some(load_data_asset),
            evict: Some(evict_data_asset),
            reload: Some(reload_data_asset),
        },
    ))
}
