//! The native despawn observer: `OnDisable` then `OnDestroy` teardown.
//!
//! Registered once per world via [`World::register_despawn_observer`], so it
//! fires for *every* despawn path the ECS routes through `World::despawn` -
//! direct despawn, recursive subtree despawn, deferred command-buffer flushes,
//! and timer-delayed destroys ticked by the schedule - each exactly once per
//! entity. It mirrors the managed teardown observer
//! (`acacia-scripting-ffi`'s `run_despawn_teardown`).
//!
//! # Firing before the column drop (the load-bearing ordering)
//!
//! The ECS fires despawn observers *while the entity's component storage is
//! still intact*, before it swap-removes the row (which runs each script
//! column's drop thunk and destroys the struct). So this observer runs
//! `OnDisable`/`OnDestroy` on the **live** instance - the callback sees its own
//! fields and can still query the entity - and only afterwards does the ECS drop
//! the struct. A script is therefore never torn down after its memory is gone,
//! and `OnDestroy` and the drop happen exactly once each, in that order.
//!
//! # Sequence, mirroring the managed teardown
//!
//! For one despawned entity, across all its native scripts (deterministic order,
//! ascending script type id):
//!
//! 1. `OnDisable` for every **lifecycle-active** instance (its attach-time
//!    `OnEnable` fired), so teardown's `OnDisable` pairs with attach's
//!    `OnEnable`. This is the managed `was_lifecycle_active` gate.
//! 2. `OnDestroy` for **every** attached instance, unconditionally.
//! 3. The detach hooks (`run_attachment_detach_hooks`) for every instance, which
//!    end what the engine's packages keep for the attachment.
//! 4. Prune the entity's lifecycle bookkeeping.
//!
//! Structural mutations a teardown callback requests (e.g. `OnDestroy`
//! despawning another entity) are deferred and flushed *after* the callbacks,
//! and the entity is marked retiring for the duration so a callback that
//! destroys its own node does not re-enter the despawn.

use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_teardown::with_script_entity_retiring;
#[cfg(feature = "std")]
use acacia_scripting_core::script_teardown::{preserve_first_panic, run_attachment_detach_hooks};

use crate::invoke::{FrameTiming, invoke_callback};
use crate::lifecycle::states_mut;
use crate::mask::Callback;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};

/// Marker resource recording that the native teardown observer is installed, so
/// [`install_native_script_teardown_observer`] is idempotent per world.
#[derive(Default, Clone, Copy, Debug)]
struct NativeTeardownObserverInstalled;

impl Resource for NativeTeardownObserverInstalled {}

/// Register the native script-teardown despawn observer on `world` (idempotent).
///
/// The observer captures the shared `registry` so it can resolve each despawned
/// entity's script columns and their `OnDisable`/`OnDestroy` thunks. Boot wiring
/// calls this alongside the managed teardown observer.
pub fn install_native_script_teardown_observer(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    if world.get_resource::<NativeTeardownObserverInstalled>().is_some() {
        return;
    }
    world.register_despawn_observer(move |world, entity| {
        run_native_despawn_teardown(world, &registry, entity);
    });
    world.insert_resource(NativeTeardownObserverInstalled);
}

/// The testable teardown core: fire `OnDisable`/`OnDestroy` for `entity`'s native
/// scripts, before the ECS drops their columns.
///
/// Exposed with `registry` passed explicitly so tests (and any caller that holds
/// the registry directly) can drive teardown without installing an observer. The
/// installed observer is a thin closure over this.
pub fn run_native_despawn_teardown(world: &mut World, registry: &NativeScriptRegistry, entity: Entity) {
    // Mark the entity retiring for the duration: a teardown callback that
    // enqueues `destroy(self)` has its `DespawnRecursive` skipped at the flush
    // below (`CoreCommand` apply checks `is_entity_retiring`), so teardown never
    // re-enters the in-progress despawn. Mirrors the managed observer.
    with_script_entity_retiring(world, entity, |world| {
        if script_commands::is_deferred_for(world) {
            // Ambient deferred window already open (e.g. a runner's command flush
            // re-entered despawn): fire directly and let the outer owner flush.
            fire_native_entity_teardown(world, registry, entity, None);
        } else {
            // No ambient window (a bare `World::despawn`, a `tick_delayed_destroys`
            // expiry, or a direct destroy): open our own, fire, close it, then
            // flush. The flush may despawn further entities and re-enter this
            // observer, so it must run in a clean, non-deferred context.
            let mut scope = script_commands::DeferredWorldScope::enter(world);
            fire_native_entity_teardown(scope.world(), registry, entity, None);
            scope.commit();
            script_commands::flush_core_commands(world);
        }
    });
}

/// Error returned when detaching a native script from an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DetachNativeScriptError {
    #[error("native script column is not registered")]
    ColumnNotRegistered,
    #[error("native script is not attached")]
    NotAttached,
    #[error("failed to remove native script component: {0}")]
    RemoveFailed(#[source] acacia_ecs::DynamicComponentError),
}

pub fn detach_native_script(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    script_type_id: acacia_scripting_core::ScriptTypeId,
) -> Result<bool, DetachNativeScriptError> {
    let component = registry
        .get(script_type_id)
        .and_then(ScriptTypeEntry::component_type_id)
        .ok_or(DetachNativeScriptError::ColumnNotRegistered)?;
    if world.component_added_at(entity, component).is_none() {
        return Err(DetachNativeScriptError::NotAttached);
    }
    with_script_entity_retiring(world, entity, |world| {
        let owns_scope = !script_commands::is_deferred_for(world);
        let mut scope = script_commands::DeferredWorldScope::enter(world);
        fire_native_entity_teardown(scope.world(), registry, entity, Some(component));
        let result = scope
            .world()
            .remove_component_by_id(entity, component)
            .map_err(DetachNativeScriptError::RemoveFailed);
        scope.commit();
        if owns_scope {
            script_commands::flush_core_commands(world);
        }
        result
    })
}

fn fire_native_entity_teardown(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    component: Option<ComponentTypeId>,
) {
    let timing = FrameTiming::read(world);
    let seams = registry.seams();

    // Which native script columns this entity actually carries. Owned data, so
    // the shared world borrows are all released before dispatch.
    let mut instances = collect_entity_teardown(world, registry, entity);
    if let Some(component) = component {
        instances.retain(|record| record.cid == component);
    }
    instances.sort_by_key(|record| record.entry.type_id().value());

    // Sub-pass 1 - `OnDisable`, only for lifecycle-active instances, BEFORE any
    // `OnDestroy` (the managed `disable` list). The bit is read at dispatch,
    // since an earlier callback's toggle may have disabled this instance where
    // it landed, and lowered before the callback, so a toggle the callback
    // issues lands against the disabled state.
    for record in &instances {
        let mut states = states_mut(world);
        if states.is_lifecycle_active(entity, record.cid) {
            states.set_lifecycle_active(entity, record.cid, false);
            if let Some(thunk) = record.entry.callback(Callback::OnDisable) {
                invoke_callback(
                    world,
                    &seams,
                    entity,
                    record.cid,
                    thunk,
                    timing,
                    record.entry.name().as_str(),
                    Callback::OnDisable,
                );
            }
        }
    }

    // Sub-pass 2 - `OnDestroy`, for every attached instance (the managed
    // `destroy` list). The instance is still live here; the ECS drops the column
    // only after this observer returns.
    for record in &instances {
        if let Some(thunk) = record.entry.callback(Callback::OnDestroy) {
            invoke_callback(
                world,
                &seams,
                entity,
                record.cid,
                thunk,
                timing,
                record.entry.name().as_str(),
                Callback::OnDestroy,
            );
        }
    }

    // Sub-pass 3 - what the engine's packages keep for the attachments, such as
    // a behavior brain's execution. A script that did not end it in `OnDestroy`
    // leaves none of it running.
    #[cfg(feature = "std")]
    let mut hook_failure = None;
    #[cfg(feature = "std")]
    for record in &instances {
        let identity = states_mut(world).attachment_identity(entity, record.cid);
        if let Some(identity) = identity {
            preserve_first_panic(&mut hook_failure, || {
                run_attachment_detach_hooks(world, entity, record.entry.type_id(), identity);
            });
        }
    }

    // The instances' UI listeners, after `OnDestroy` so one it added goes too;
    // a slot left behind would hold its callable until its node left the
    // document.
    #[cfg(feature = "ui")]
    for record in &instances {
        if let Some(identity) = states_mut(world).attachment_identity(entity, record.cid) {
            acacia_ui_mount::dom::ops::remove_listeners_of(
                world,
                acacia_ui_api::UIListenerHostKind::Rust,
                Some(identity),
            );
        }
    }

    // The callbacks have run on live state; drop this entity's bookkeeping now.
    if let Some(component) = component {
        states_mut(world).remove_instance(entity, component);
    } else {
        states_mut(world).remove_entity(entity);
    }
    #[cfg(feature = "std")]
    if let Some(payload) = hook_failure {
        std::panic::resume_unwind(payload);
    }
}

/// One attached native script found on a despawning entity.
struct TeardownRecord<'a> {
    entry: &'a ScriptTypeEntry,
    cid: ComponentTypeId,
}

/// Collect every native script attached to `entity`: for each registered type
/// with a column the entity carries, its entry and column id.
fn collect_entity_teardown<'a>(
    world: &World,
    registry: &'a NativeScriptRegistry,
    entity: Entity,
) -> Vec<TeardownRecord<'a>> {
    registry
        .iter()
        .filter_map(|entry| {
            let cid = entry.component_type_id()?;
            // Attached iff the entity actually carries this script's column.
            world
                .has_component_by_id(entity, cid)
                .then_some(TeardownRecord { entry, cid })
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/teardown/mod.rs"]
mod tests;
