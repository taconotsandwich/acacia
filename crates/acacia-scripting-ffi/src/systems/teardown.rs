//! ECS despawn observer that runs managed script teardown.
//!
//! This is the single consolidated hook for firing script `OnDisable`/`OnDestroy`
//! on entity despawn. It is registered once per world (by [`ScriptingPlugin`])
//! via [`acacia_ecs::world::World::register_despawn_observer`], so *every*
//! despawn path -- immediate entity/node destroys, recursive subtree destroys,
//! command-buffer flushes, and (crucially) timer-delayed destroys driven by the
//! ECS schedule's `tick_delayed_destroys` -- routes through it. The actual
//! callback firing lives in `acacia_scripting_core::script_teardown`.
//!
//! [`ScriptingPlugin`]: crate::ScriptingPlugin

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, dispatch_controls};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_teardown::{
    ScriptTeardownObserverInstalled, collect_entity_script_teardown,
    fire_entity_reference_teardown, is_script_entity_retiring, with_script_entity_retiring,
};

use super::guards::DeferredDispatchGuard;
use crate::lifecycle_graph::dispatch_lifecycle_teardown;

mod state;

pub use state::{begin_managed_play_teardown, end_managed_play_teardown};
pub(crate) use state::{
    begin_script_retirement, clear_script_teardown_state, finish_script_retirement,
    is_managed_play_teardown_active, is_script_retiring,
};

pub(crate) fn is_entity_retiring(world: &World, entity: Entity) -> bool {
    is_script_entity_retiring(world, entity)
}

/// Register the script-teardown despawn observer on `world`.
///
/// Idempotent per world in practice: the plugin (and each lifecycle-enabled test
/// world) calls this exactly once at setup, mirroring where the `ScriptDispatcher`
/// resource is installed.
pub fn install_script_teardown_observer(world: &mut World) {
    if world
        .get_resource::<ScriptTeardownObserverInstalled>()
        .is_some()
    {
        return;
    }
    world.register_despawn_observer(run_despawn_teardown);
    world.insert_resource(ScriptTeardownObserverInstalled);
}

/// Fire managed script teardown for one entity that is about to be despawned.
///
/// Two situations flow through here, distinguished by whether a script dispatch
/// context (thread-local world pointer) is already active:
///
/// * **Ambient dispatch active** (immediate entity/node destroy, or a nested
///   despawn during a flush): we are already inside an FFI call holding the world
///   pointer under an exclusive borrow. Fire teardown directly. Re-entrant FFI
///   world access from `OnDestroy` is blocked by the active borrow, exactly as in
///   `acacia_script_detach`. Entering the world pointer again here would be a
///   double-enter, so we deliberately do not.
///
/// * **No ambient dispatch** (the ECS `tick_delayed_destroys` schedule step,
///   which installs no guard): open a dispatch window -- bind the world from
///   this observer's own borrow and enter deferred-command mode -- so
///   `OnDestroy` callbacks can re-enter FFI
///   normally. Structural mutations (e.g. `OnDestroy` despawning another entity)
///   are recorded as deferred commands instead of mutating the world mid-despawn,
///   which keeps the in-progress despawn's iteration sound. The window is closed
///   before the deferred commands are flushed, so the flush (which may despawn
///   further entities and re-enter this observer) runs in a clean context.
fn run_despawn_teardown(world: &mut World, entity: Entity) {
    let entity_bits = ((entity.generation() as u64) << 32) | entity.index() as u64;
    with_script_entity_retiring(world, entity, |world| {
        let ambient_deferred = script_commands::is_deferred_for(world);
        let different_world_is_active = world_ptr::current_world_address()
            .is_some_and(|address| address != std::ptr::from_ref(world) as usize);
        if different_world_is_active
            && acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        {
            panic!(
                "managed despawn teardown cannot run while a different World FFI context is active"
            );
        }
        let revisions_before = world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .map(|store| store.revisions())
            .unwrap_or_default();
        let mut failure = None;
        let windowed = world_ptr::enter_world(world, |scope| {
            scope.with_mut(|world| {
                let mut deferred = DeferredDispatchGuard::enter(world);
                let world = deferred.world();
                run_entity_teardown_payload(world, entity, entity_bits, &mut failure);
                preserve_first_panic(&mut failure, || {
                    super::index::remove_indexed_entity(world, entity, revisions_before);
                });
            })
        });
        match windowed {
            Some(()) => {
                if failure.is_none() && !ambient_deferred {
                    preserve_first_panic(&mut failure, || {
                        super::sequential::flush_script_commands(world);
                    });
                }
            }
            None => {
                run_entity_teardown_payload(world, entity, entity_bits, &mut failure);
                preserve_first_panic(&mut failure, || {
                    super::index::remove_indexed_entity(world, entity, revisions_before);
                });
            }
        }
        if let Some(payload) = failure {
            crate::lifecycle_graph::abort_lifecycle_dispatch(world);
            resume_unwind(payload);
        }
    });
}

fn run_entity_teardown_payload(
    world: &mut World,
    entity: Entity,
    entity_bits: u64,
    failure: &mut Option<PanicPayload>,
) {
    preserve_first_panic(failure, || {
        let teardown = collect_entity_script_teardown(world, entity);
        if !teardown.is_empty() {
            let (disable, destroy) = teardown.into_entries();
            let accepted = dispatch_lifecycle_teardown(world, disable, destroy);
            if !accepted
                && acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
            {
                panic!("managed script teardown dispatch was rejected");
            }
        }
    });
    preserve_first_panic(failure, || {
        if let Some(store) = world.get_resource_mut::<acacia_scripting_core::ManagedScriptStore>() {
            store.remove_entity(entity);
        }
    });
    preserve_first_panic(failure, || {
        if let Err(error) = fire_entity_reference_teardown(world, entity) {
            panic!("script reference teardown failed: {error}");
        }
    });
    preserve_first_panic(failure, || {
        if let Err(error) = crate::ffi::script::remove_script_packet_entity(world, entity_bits) {
            panic!("{error}");
        }
    });
    preserve_first_panic(failure, || {
        if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
            return;
        }
        let accepted = dispatch_controls(
            world,
            &[DispatchControlBatch::EntityDestroyed { entity_bits }],
        );
        if !accepted
            && acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        {
            panic!("managed entity-destroyed notification dispatch was rejected");
        }
    });
}

type PanicPayload = Box<dyn Any + Send + 'static>;

fn preserve_first_panic(failure: &mut Option<PanicPayload>, action: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(action))
        && failure.is_none()
    {
        *failure = Some(payload);
    }
}

#[cfg(test)]
#[path = "../tests/systems/teardown/mod.rs"]
mod tests;
