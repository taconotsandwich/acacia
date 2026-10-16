//! Native-script `OnEnable` / `OnDisable` at the barrier that lands a toggle.
//!
//! A script's enable bit changes only at a barrier: when the exclusive callback
//! that toggled it returns, or at a declared node's flush. Whichever barrier
//! moves an instance's effective gate (`enabled && is_active_in_hierarchy`)
//! fires the transition callback there, in the same frame, before the next
//! script callback runs. The update pass's head sub-pass
//! ([`crate::runners`]) stays the catch-all for engine-side writes that bypass
//! every barrier.
//!
//! [`ScriptTransitions`] maps each script column to its transition callbacks,
//! so a barrier that only knows `(entity, column)` can still dispatch them. A
//! column it does not list (a plain enableable component) just takes the bit.

use acacia_core::__private::collections::HashMap;
use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_scripting_core::script_commands;

use crate::ctx::ScriptSeams;
use crate::invoke::{invoke_callback, FrameTiming};
use crate::lifecycle::states_mut;
use crate::mask::Callback;
use crate::registry::records::CallbackThunk;
use crate::registry::ScriptTypeEntry;

/// One script column's transition callbacks, under the script's name.
#[derive(Clone, Copy)]
pub(crate) struct ColumnTransitions<'n> {
    pub(crate) name: &'n str,
    pub(crate) on_enable: Option<CallbackThunk>,
    pub(crate) on_disable: Option<CallbackThunk>,
}

impl<'n> ColumnTransitions<'n> {
    pub(crate) fn of(entry: &'n ScriptTypeEntry) -> Self {
        Self {
            name: entry.name().as_str(),
            on_enable: entry.callback(Callback::OnEnable),
            on_disable: entry.callback(Callback::OnDisable),
        }
    }
}

/// The world's script columns and their transition callbacks, filled as the
/// columns register.
#[derive(Default)]
pub(crate) struct ScriptTransitions {
    columns: HashMap<ComponentTypeId, ColumnTransitions<'static>>,
}

impl Resource for ScriptTransitions {}

/// Record `cid` as a script column with `transitions`.
pub(crate) fn register_column(
    world: &mut World,
    cid: ComponentTypeId,
    transitions: ColumnTransitions<'static>,
) {
    if world.get_resource::<ScriptTransitions>().is_none() {
        world.insert_resource(ScriptTransitions::default());
    }
    world
        .get_resource_mut::<ScriptTransitions>()
        .expect("ScriptTransitions was just ensured present")
        .columns
        .insert(cid, transitions);
}

fn column(world: &World, cid: ComponentTypeId) -> Option<ColumnTransitions<'static>> {
    world
        .get_resource::<ScriptTransitions>()?
        .columns
        .get(&cid)
        .copied()
}

fn is_effective(world: &World, entity: Entity, cid: ComponentTypeId) -> bool {
    world.is_instance_enabled_by_id(entity, cid, 0) && world.is_active_in_hierarchy(entity)
}

/// Land one toggle: write the bit, then fire the transition it causes.
pub(crate) fn land_enable(
    world: &mut World,
    seams: &ScriptSeams,
    timing: FrameTiming,
    entity: Entity,
    cid: ComponentTypeId,
    enabled: bool,
) {
    let Some(transitions) = column(world, cid) else {
        world.set_instance_enabled_by_id(entity, cid, 0, enabled);
        return;
    };
    let was = is_effective(world, entity, cid);
    world.set_instance_enabled_by_id(entity, cid, 0, enabled);
    if is_effective(world, entity, cid) != was {
        settle(world, seams, timing, entity, cid, transitions);
    }
}

/// Land every toggle an exclusive callback queued, in queue order. A
/// transition callback's own toggles land when it returns, ahead of the rest.
pub(crate) fn land_pending_enables(world: &mut World, seams: &ScriptSeams, timing: FrameTiming) {
    let pending = states_mut(world).take_pending_enables();
    for (entity, cid, enabled) in pending {
        land_enable(world, seams, timing, entity, cid, enabled);
    }
}

/// Re-settle `cid`'s instance on `entity` after a barrier wrote its
/// `lifecycle_active` bit, in case a toggle landed against the old value.
pub(crate) fn resettle(
    world: &mut World,
    seams: &ScriptSeams,
    timing: FrameTiming,
    entity: Entity,
    cid: ComponentTypeId,
) {
    if let Some(transitions) = column(world, cid) {
        settle(world, seams, timing, entity, cid, transitions);
    }
}

/// Fire the transition `entity`'s instance in `cid` is owed: the one its
/// effective gate calls for when that differs from the `lifecycle_active` bit
/// its last transition recorded.
///
/// The bit advances before the callback runs, so a toggle the callback issues
/// lands against the new state, and it advances whether or not the type
/// implements the callback, so teardown's `OnDisable` pairing stays exact.
/// Returns whether the callback completed; `None` when none ran.
pub(crate) fn settle(
    world: &mut World,
    seams: &ScriptSeams,
    timing: FrameTiming,
    entity: Entity,
    cid: ComponentTypeId,
    transitions: ColumnTransitions<'_>,
) -> Option<bool> {
    let effective = is_effective(world, entity, cid);
    let states = states_mut(world);
    if states.is_lifecycle_active(entity, cid) == effective {
        return None;
    }
    states.set_lifecycle_active(entity, cid, effective);
    let (thunk, callback) = if effective {
        (transitions.on_enable?, Callback::OnEnable)
    } else {
        (transitions.on_disable?, Callback::OnDisable)
    };
    let (name, deferred) = (
        transitions.name,
        script_commands::is_deferred_for(world as *mut World),
    );
    if deferred {
        return Some(invoke_callback(
            world, seams, entity, cid, thunk, timing, name, callback,
        ));
    }
    // A barrier outside any pass: the callback's commands apply right after it.
    let mut scope = script_commands::DeferredWorldScope::enter(world);
    let completed = invoke_callback(
        scope.world(),
        seams,
        entity,
        cid,
        thunk,
        timing,
        name,
        callback,
    );
    scope.commit();
    script_commands::flush_core_commands(world);
    Some(completed)
}
