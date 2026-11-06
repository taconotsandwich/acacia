use super::ScriptRpcContext;
use super::{ScriptRpcInbox, ScriptRpcInvocation, take_script_rpc};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::{
    ManagedScriptStore, PendingScriptFields, ScriptTypeId, ScriptTypeMap,
    managed_dispatch::{DispatchControlBatch, DispatchMethodTarget, dispatch_controls},
};
use std::collections::HashSet;

pub(crate) fn attachment_identity(world: &World, entity: Entity, script_type: u64) -> Option<u64> {
    #[cfg(feature = "native-script-replication")]
    if let Some(native) =
        world.get_resource::<crate::replication::script::NativeScriptReplication>()
    {
        if let Some(entry) = native.registry.get(ScriptTypeId(script_type)) {
            let cid = entry.component_type_id()?;
            return world
                .get_resource::<acacia_script_rs::lifecycle::NativeScriptStates>()?
                .attachment_identity(entity, cid)
                .filter(|_| world.has_component_by_id(entity, cid));
        }
    }
    world
        .get_resource::<ManagedScriptStore>()?
        .get(entity, ScriptTypeId(script_type))
        .map(|entry| entry.insertion_sequence())
}

enum Target {
    Pending,
    Missing,
    Managed(DispatchMethodTarget),
    #[cfg(feature = "native-script-replication")]
    Native(std::sync::Arc<acacia_script_rs::NativeScriptRegistry>),
}

fn resolve_target(world: &World, invocation: &ScriptRpcInvocation) -> Target {
    let entity = invocation.context.entity;
    let script_type = ScriptTypeId(invocation.method.script_type);
    #[cfg(feature = "native-script-replication")]
    if let Some(native) =
        world.get_resource::<crate::replication::script::NativeScriptReplication>()
    {
        if let Some(entry) = native.registry.get(script_type) {
            let pending = world
                .get_component::<PendingScriptFields>(entity)
                .is_some_and(|pending| pending.scripts.contains_key(entry.name().as_str()));
            if pending {
                return Target::Pending;
            }
            return if entry
                .component_type_id()
                .is_some_and(|cid| world.has_component_by_id(entity, cid))
            {
                Target::Native(native.registry.clone())
            } else {
                Target::Missing
            };
        }
    }
    if let Some(store) = world.get_resource::<ManagedScriptStore>() {
        if let Some(entry) = store.get(entity, script_type) {
            if entry.slot().gc_handle == 0 || entry.attachment_identity() == 0 {
                return Target::Pending;
            }
            if world
                .get_resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
                .is_none_or(|dispatcher| dispatcher.dispatch_packet.is_none())
            {
                return Target::Pending;
            }
            if world
                .get_resource::<acacia_scripting_core::ScriptDispatchScope>()
                .is_none()
            {
                return Target::Pending;
            }
            return Target::Managed(DispatchMethodTarget {
                gc_handle: entry.slot().gc_handle,
                entity_bits: entry.slot().entity_bits,
                script_type_id: script_type.0,
                attachment_identity: entry.attachment_identity(),
                method_id: invocation.method.id,
            });
        }
    }
    let pending = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|types| types.active_info(script_type).map(|info| info.name.clone()))
        .is_some_and(|name| {
            world
                .get_component::<PendingScriptFields>(entity)
                .is_some_and(|pending| pending.scripts.contains_key(&name))
        });
    if pending {
        Target::Pending
    } else {
        Target::Missing
    }
}

fn managed_payload(invocation: &ScriptRpcInvocation) -> Vec<u8> {
    let context = invocation.context;
    let mut payload = Vec::with_capacity(40 + invocation.payload.len());
    payload.extend_from_slice(&context.sender.0.to_le_bytes());
    payload.extend_from_slice(&context.network_entity.get().to_le_bytes());
    payload.extend_from_slice(&context.sequence.to_le_bytes());
    payload.extend_from_slice(&context.received_frame.to_le_bytes());
    payload.extend_from_slice(&context.input_tick.to_le_bytes());
    payload.extend_from_slice(&(context.phase as u32).to_le_bytes());
    payload.extend_from_slice(&invocation.payload);
    payload
}

pub(crate) fn dispatch_script_rpcs(world: &mut World) {
    let count = world
        .get_resource::<ScriptRpcInbox>()
        .map_or(0, |inbox| inbox.pending_len());
    let mut blocked = HashSet::new();
    for _ in 0..count {
        let Some(invocation) = take_script_rpc(world) else {
            break;
        };
        let sender = invocation.context.sender;
        let target = if world
            .get_resource::<ScriptRpcInbox>()
            .is_some_and(|inbox| inbox.is_script_method(invocation.method.id))
        {
            resolve_target(world, &invocation)
        } else {
            Target::Pending
        };
        if blocked.contains(&sender) || matches!(target, Target::Pending) {
            blocked.insert(sender);
            if let Some(inbox) = world.get_resource_mut::<ScriptRpcInbox>() {
                inbox.retain_pending(invocation);
            }
            continue;
        }
        let execution = super::ScriptRpcExecution::new(world, &invocation);
        if invocation.method.predict && execution.input.is_err() {
            continue;
        }
        let completed = invoke(world, &invocation, target);
        if completed && invocation.method.predict {
            if let Err(error) = execution.apply(world) {
                tracing::debug!(%error, "discarded invalid predicted input acknowledgment");
            }
        }
    }
}

fn dispatch_managed_rpc(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    let scope = *world.resource::<acacia_scripting_core::ScriptDispatchScope>();
    let mut invoked = false;
    let mut completed = false;
    let accepted = scope.run(world, &mut |world| {
        assert!(!invoked, "RPC callback scope invoked more than once");
        invoked = true;
        completed = dispatch_controls(world, controls);
    });
    assert_eq!(
        accepted, invoked,
        "RPC callback scope violated its execution contract"
    );
    accepted && completed
}

pub(crate) fn dispatch_local(world: &mut World, invocation: &ScriptRpcInvocation) -> bool {
    let target = resolve_target(world, invocation);
    invoke(world, invocation, target)
}

fn invoke(world: &mut World, invocation: &ScriptRpcInvocation, target: Target) -> bool {
    #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
    let _acknowledgment = super::input::InputAcknowledgmentScope::enter();
    let execution = super::ScriptRpcExecution::new(world, invocation);
    let previous = world.remove_resource::<ScriptRpcContext>();
    world.insert_resource(invocation.context);
    let previous_execution = {
        let previous = world.remove_resource::<super::ScriptRpcExecution>();
        world.insert_resource(execution);
        previous
    };
    let completed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match target {
        Target::Managed(target) => dispatch_managed_rpc(
            world,
            &[DispatchControlBatch::Method {
                target,
                payload: managed_payload(invocation),
            }],
        ),
        #[cfg(feature = "native-script-replication")]
        Target::Native(registry) => acacia_script_rs::rpc::invoke_native_rpc(
            world,
            &registry,
            invocation.context.entity,
            ScriptTypeId(invocation.method.script_type),
            invocation.method.id,
            &invocation.payload,
        ),
        Target::Missing | Target::Pending => false,
    }));
    world.remove_resource::<ScriptRpcContext>();
    if let Some(previous) = previous {
        world.insert_resource(previous);
    }
    {
        world.remove_resource::<super::ScriptRpcExecution>();
        if let Some(previous) = previous_execution {
            world.insert_resource(previous);
        }
    }
    match completed {
        Ok(completed) => completed,
        Err(error) => std::panic::resume_unwind(error),
    }
}
