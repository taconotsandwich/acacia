use acacia_ecs::World;
use acacia_scripting_core::ScriptTypeMap;

use super::{ScriptRpcError, ScriptRpcInbox};

pub(crate) fn synchronize_script_rpc_methods(world: &mut World) -> Result<(), ScriptRpcError> {
    let methods = world
        .get_resource::<ScriptTypeMap>()
        .map(|types| types.rpc_methods().collect::<Vec<_>>())
        .unwrap_or_default();
    #[cfg(feature = "native-script-replication")]
    let methods = {
        let mut methods = methods;
        if let Some(native) =
            world.get_resource::<crate::replication::script::NativeScriptReplication>()
        {
            methods.extend(
                native
                    .registry
                    .iter()
                    .flat_map(|entry| entry.rpc_methods().iter().copied()),
            );
        }
        methods
    };
    world
        .get_resource_mut::<ScriptRpcInbox>()
        .ok_or(ScriptRpcError::PeerNotReady)?
        .synchronize_owned_methods(methods)
}
