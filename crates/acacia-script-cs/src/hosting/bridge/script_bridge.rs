use std::path::Path;

use super::CoreClrHost;
use super::callback::{callback_error, require_managed_abi};
use super::managed_types;
use crate::data_dispatch::DataDispatcher;
use crate::dispatch::ScriptDispatcher;
use crate::hosting::abi::ManagedHostKind;
use crate::hosting::runtime::{CoreClrRuntime, ScriptingError};

impl CoreClrHost {
    pub fn resolve_dispatchers(
        &self,
        engine_dll: &Path,
    ) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        resolve_dispatchers(&self.runtime, self.host_kind, engine_dll)
    }
}

fn resolve_dispatchers(
    runtime: &CoreClrRuntime,
    host_kind: ManagedHostKind,
    engine_dll: &Path,
) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
    require_managed_abi(
        runtime,
        host_kind,
        engine_dll,
        managed_types::NATIVE_ENTRY,
        "GetVersion",
    )?;

    let bridge_type = managed_types::SCRIPT_BRIDGE;
    let data_bridge_type = managed_types::DATA_BRIDGE;
    // SAFETY: `ScriptBridge.DispatchPacket` and the `DataBridge` methods are
    // the `UnmanagedCallersOnly` entries whose native signatures are the
    // dispatcher field types they fill.
    unsafe {
        let dispatch_packet = runtime
            .get_function_pointer(engine_dll, bridge_type, "DispatchPacket")
            .map_err(callback_error(bridge_type, "DispatchPacket"))?;
        let load_data_asset = runtime
            .get_function_pointer(engine_dll, data_bridge_type, "LoadDataAsset")
            .map_err(callback_error(data_bridge_type, "LoadDataAsset"))?;
        let evict_data_asset = runtime
            .get_function_pointer(engine_dll, data_bridge_type, "EvictDataAsset")
            .map_err(callback_error(data_bridge_type, "EvictDataAsset"))?;
        let reload_data_asset = runtime
            .get_function_pointer(engine_dll, data_bridge_type, "ReloadDataAsset")
            .map_err(callback_error(data_bridge_type, "ReloadDataAsset"))?;

        Ok((
            ScriptDispatcher {
                dispatch_packet: Some(dispatch_packet),
            },
            DataDispatcher {
                load: Some(load_data_asset),
                evict: Some(evict_data_asset),
                reload: Some(reload_data_asset),
            },
        ))
    }
}
