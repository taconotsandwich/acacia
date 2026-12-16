//! Named methods a timeline method-call clip can fire on a Rust script: the
//! native counterpart of the managed script method tables.

use alloc::sync::Arc;
use core::any::Any;

use acacia_ecs::{Entity, World};
pub use acacia_scripting_core::native_script_methods::{NativeMethodFailure, NativeScriptMethods};

use crate::registry::records::CallbackStatus;
use crate::{ctx::ScriptCtx, registry::NativeScriptRegistry};
use acacia_scripting_core::ScriptTypeId;

#[cfg(feature = "plugin")]
pub(crate) mod export;

/// The plugin-side entry a host calls to run one named method.
pub type MethodThunk = fn(&mut dyn Any, &mut ScriptCtx<'_>, &str) -> CallbackStatus;

/// Implemented by `#[script_methods]` on a script's inherent impl.
pub trait ScriptMethods {
    /// The method names, in ordinal order.
    const METHODS: &'static [&'static str];

    /// Run `method`. Returns false when no method has that name.
    fn invoke_method(&mut self, ctx: &mut ScriptCtx<'_>, method: &str) -> bool;
}

/// Run `method` on `entity`'s instance of `script_type`, with the same
/// deferred-command scope an RPC gets: commands land when the outermost scope
/// commits, and a fault drops the commands this call queued.
pub fn invoke_native_method(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    script_type: ScriptTypeId,
    method: &str,
) -> Result<(), NativeMethodFailure> {
    let entry = registry.get(script_type).ok_or(NativeMethodFailure::UnknownScript)?;
    if !entry.has_method(method) {
        return Err(NativeMethodFailure::UnknownMethod);
    }
    let (Some(cid), Some(thunk)) = (entry.component_type_id(), entry.method_thunk()) else {
        return Err(NativeMethodFailure::UnknownScript);
    };
    if !world.has_component_by_id(entity, cid) {
        return Err(NativeMethodFailure::MissingScript);
    }
    if invoke_instance_callback(
        world,
        registry,
        entity,
        cid,
        entry.name().as_str(),
        "method",
        |instance, ctx| thunk(instance, ctx, method),
    ) {
        Ok(())
    } else {
        Err(NativeMethodFailure::Faulted)
    }
}

pub(crate) fn invoke_instance_callback(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    cid: acacia_ecs::ComponentTypeId,
    script_name: &str,
    operation: &str,
    invoke: impl FnOnce(&mut dyn Any, &mut ScriptCtx<'_>) -> CallbackStatus,
) -> bool {
    use acacia_scripting_core::script_commands;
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
        script_name,
        operation,
        invoke,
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

/// Publish every registered script type's method table, and an invoke function
/// bound to `registry`, as the world's [`NativeScriptMethods`].
pub fn install_native_script_methods(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    let invoke_registry = Arc::clone(&registry);
    let mut methods = NativeScriptMethods::new(Arc::new(move |world, entity, script_type, method| {
        invoke_native_method(world, &invoke_registry, entity, script_type, method)
    }));
    for entry in registry.iter().filter(|entry| !entry.methods().is_empty()) {
        methods.register(entry.name().as_str(), entry.type_id(), entry.methods().to_vec());
    }
    world.insert_resource(methods);
}

#[cfg(test)]
#[path = "tests/methods.rs"]
mod tests;
