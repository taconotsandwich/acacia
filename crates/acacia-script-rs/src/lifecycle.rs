//! Per-instance lifecycle bookkeeping for native scripts.
//!
//! A Rust script *is* its ECS blob column: the struct is the component, with no
//! side store for its data (see [`crate::storage`]). Two pieces of pure
//! lifecycle *bookkeeping*, however, have nowhere to live in that column:
//!
//! - **`started`** - whether the update runner has already run this instance's
//!   `Start` (so `Start` fires exactly once, and `FixedUpdate`/`LateUpdate` wait
//!   for it). The managed mirror is `ScriptSlot::started`.
//! - **`lifecycle_active`** - the attach-time `enabled && is_active_in_hierarchy`
//!   value, i.e. *whether `OnEnable` fired*. Teardown fires `OnDisable` iff this
//!   is set, so the teardown `OnDisable` pairs exactly with the attach
//!   `OnEnable`. The managed mirror is `ManagedScriptStore`'s `lifecycle_active`
//!   / `was_lifecycle_active`.
//!
//! [`NativeScriptStates`] is the side table that holds them, keyed by
//! `(entity, script column)`. The key carries the [`Entity`] generation, so a
//! recycled entity index never reads a stale predecessor's flags.

use std::collections::HashMap;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

/// The two per-instance lifecycle bookkeeping bits a script column cannot hold.
#[derive(Clone, Copy, Debug, Default)]
struct InstanceState {
    /// Set once the update runner has run this instance's `Start` sub-pass.
    started: bool,
    /// Whether the instance is lifecycle-active - `true` exactly when its
    /// attach-time `OnEnable` fired. Gates the teardown `OnDisable`.
    lifecycle_active: bool,
}

/// The side table of per-instance native-script lifecycle flags.
///
/// Installed as a world [`Resource`]. Seeded by the attach router, advanced by
/// the update runner, read by every stage runner and by teardown, and pruned by
/// teardown when an entity despawns. Lazily created on first use, so a runner or
/// teardown observer works even on a world where attach has not run.
#[derive(Default)]
pub struct NativeScriptStates {
    states: HashMap<(Entity, ComponentTypeId), InstanceState>,
}

impl Resource for NativeScriptStates {}

impl NativeScriptStates {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed an instance at attach time. `lifecycle_active` is the attach gate's
    /// `enabled && is_active_in_hierarchy` - i.e. whether `OnEnable` fired -
    /// captured so teardown's `OnDisable` pairs with it. `started` begins false.
    pub(crate) fn seed_attached(
        &mut self,
        entity: Entity,
        cid: ComponentTypeId,
        lifecycle_active: bool,
    ) {
        self.states.insert(
            (entity, cid),
            InstanceState {
                started: false,
                lifecycle_active,
            },
        );
    }

    /// Whether this instance's `Start` has already run.
    pub(crate) fn is_started(&self, entity: Entity, cid: ComponentTypeId) -> bool {
        self.states.get(&(entity, cid)).is_some_and(|s| s.started)
    }

    /// Mark this instance started (idempotent). An instance with no state yet -
    /// e.g. a runtime-cloned instance that never went through attach - is created
    /// lazily as *not* lifecycle-active (it never received `OnEnable`, so
    /// teardown must not fire an unpaired `OnDisable` for it).
    pub(crate) fn mark_started(&mut self, entity: Entity, cid: ComponentTypeId) {
        self.states.entry((entity, cid)).or_default().started = true;
    }

    /// Whether this instance is lifecycle-active (its `OnEnable` fired and no
    /// `OnDisable` has fired since). Absent state reads as `false`.
    pub(crate) fn is_lifecycle_active(&self, entity: Entity, cid: ComponentTypeId) -> bool {
        self.states
            .get(&(entity, cid))
            .is_some_and(|s| s.lifecycle_active)
    }

    /// Drop every entry for `entity` (across all its script columns). Called by
    /// teardown after the callbacks fire.
    pub(crate) fn remove_entity(&mut self, entity: Entity) {
        self.states.retain(|(e, _), _| *e != entity);
    }

    /// Number of tracked instances (test-only).
    #[cfg(test)]
    pub(crate) fn tracked(&self) -> usize {
        self.states.len()
    }
}

/// Borrow the world's [`NativeScriptStates`] mutably, inserting an empty one if
/// it is absent. Every writer (attach seed, runner mark-started, teardown prune)
/// goes through here so no caller has to pre-install the resource.
pub(crate) fn states_mut(world: &mut World) -> &mut NativeScriptStates {
    if world.get_resource::<NativeScriptStates>().is_none() {
        world.insert_resource(NativeScriptStates::new());
    }
    world
        .get_resource_mut::<NativeScriptStates>()
        .expect("NativeScriptStates was just ensured present")
}
