use core::any::Any;

pub use acacia_scripting_core::script_rpc::{ScriptRpcDirection, ScriptRpcMethod};

use crate::ScriptCtx;
use crate::registry::records::CallbackStatus;

pub trait ScriptNetworkContract {
    const NETWORK_CONTRACT: &'static str;
}

pub type RpcThunk = fn(&mut dyn Any, &mut ScriptCtx<'_>, u64, &[u8]) -> CallbackStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptRpcInvocationError {
    UnknownMethod,
    InvalidArguments,
}

/// Implemented by generated native script RPC bindings.
pub trait ScriptRpcMethods {
    /// Every RPC the script declares, built once on first use.
    fn rpc_methods() -> &'static [ScriptRpcMethod];
    fn invoke_rpc(
        &mut self,
        ctx: &mut ScriptCtx<'_>,
        method: u64,
        arguments: &[u8],
    ) -> Result<(), ScriptRpcInvocationError>;
}

pub fn invoke_native_rpc(
    world: &mut acacia_ecs::World,
    registry: &crate::NativeScriptRegistry,
    entity: acacia_ecs::Entity,
    script_type: crate::ScriptTypeId,
    method: u64,
    arguments: &[u8],
) -> bool {
    use acacia_scripting_core::script_commands;
    let Some(entry) = registry.get(script_type) else {
        return false;
    };
    if !entry
        .rpc_methods()
        .iter()
        .any(|descriptor| descriptor.id == method)
    {
        return false;
    }
    let (Some(cid), Some(thunk)) = (entry.component_type_id(), entry.rpc_thunk()) else {
        return false;
    };
    let timing = crate::invoke::FrameTiming::read(world);
    let seams = registry.seams();
    let owns_scope = !script_commands::is_deferred_for(world);
    let mut scope = script_commands::DeferredWorldScope::enter(world);
    let completed = crate::invoke::invoke_instance(
        scope.world(),
        &seams,
        entity,
        cid,
        timing,
        entry.name().as_str(),
        "RPC",
        |instance, ctx| thunk(instance, ctx, method, arguments),
    );
    if completed {
        scope.commit();
    } else {
        drop(scope);
    }
    if owns_scope {
        script_commands::flush_core_commands(world);
    }
    completed
}

#[cfg(test)]
#[path = "tests/rpc.rs"]
mod tests;
