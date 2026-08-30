//! Per-instance lifecycle bookkeeping for native scripts.
//!
//! A Rust script *is* its ECS blob column: the struct is the component, with no
//! side store for its data (see [`crate::storage`]). Three pieces of pure
//! lifecycle *bookkeeping*, however, have nowhere to live in that column:
//!
//! - **`enabled`** - the per-attachment enabled flag: authored on the node file,
//!   runtime-toggleable through
//!   [`ScriptCtx::set_script_enabled`](crate::ctx::ScriptCtx::set_script_enabled).
//!   The stage runners gate every tick on `enabled && is_active_in_hierarchy`.
//!   The managed mirror is `ScriptSlot::enabled`.
//! - **`started`** - whether the update runner has already run this instance's
//!   `Start` (so `Start` fires exactly once, and `FixedUpdate`/`LateUpdate` wait
//!   for it). The managed mirror is `ScriptSlot::started`.
//! - **`lifecycle_active`** - whether the instance's most recent
//!   `OnEnable`/`OnDisable` transition left it enable-side, i.e. *whether an
//!   `OnEnable` fired with no `OnDisable` since*. Seeded at attach, advanced by
//!   the update pass's transition sub-pass whenever it diverges from the current
//!   `enabled && is_active_in_hierarchy`, and read by teardown so its `OnDisable`
//!   pairs exactly with the last `OnEnable`. The managed mirror is
//!   `ManagedScriptStore`'s `lifecycle_active` / `was_lifecycle_active`.
//!
//! [`NativeScriptStates`] is the side table that holds them, keyed by
//! `(entity, script column)`. The key carries the [`Entity`] generation, so a
//! recycled entity index never reads a stale predecessor's flags. An instance
//! with **no** entry (e.g. a runtime clone that never went through attach) reads
//! as enabled, unstarted, and not lifecycle-active - so the next update pass
//! fires its `OnEnable` and `Start` exactly as if it had just been attached
//! enabled.
//!
//! # Deferred writes (the declared arm)
//!
//! A *declared* script node runs on a worker thread with no write access to this
//! resource, so its two write paths are buffered instead of applied in place:
//! the transition sub-pass's `lifecycle_active` advances, and any
//! `set_script_enabled` a callback issued (pushed onto this module's
//! worker-thread-local queue, drained by the node after its pass). The node
//! applies both at the flush barrier via [`apply_state_writes`], before its
//! buffered structural commands - so a same-barrier despawn's teardown reads the
//! post-pass bits.

use alloc::vec::Vec;
use core::cell::RefCell;

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

/// The per-instance lifecycle bookkeeping bits a script column cannot hold.
#[derive(Clone, Copy, Debug)]
struct InstanceState {
    /// The per-attachment enabled flag (authored, runtime-toggleable).
    enabled: bool,
    /// Set once the update runner has run this instance's `Start` sub-pass.
    started: bool,
    /// Whether the instance is lifecycle-active - `true` exactly when its last
    /// enable/disable transition was an `OnEnable`. Gates the next `OnDisable`.
    lifecycle_active: bool,
}

/// A lazily-created entry (one that never went through attach - a runtime
/// clone) is an *enabled*, unstarted, not-yet-lifecycle-active instance: the
/// next update pass owes it `OnEnable` and `Start`.
impl Default for InstanceState {
    fn default() -> Self {
        Self {
            enabled: true,
            started: false,
            lifecycle_active: false,
        }
    }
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

    /// Seed an instance at attach time, before its attach callbacks fire (so a
    /// callback's own `set_script_enabled` lands on - and persists in - this
    /// entry). `enabled` is the authored flag; `started` and `lifecycle_active`
    /// begin false, the latter raised by the attach pass after its `OnEnable`
    /// gate resolves.
    pub(crate) fn seed_attached(&mut self, entity: Entity, cid: ComponentTypeId, enabled: bool) {
        self.states.insert(
            (entity, cid),
            InstanceState {
                enabled,
                started: false,
                lifecycle_active: false,
            },
        );
    }

    /// The instance's per-attachment enabled flag. Absent state reads as `true`
    /// (the lazily-created default: see the type docs).
    pub(crate) fn is_enabled(&self, entity: Entity, cid: ComponentTypeId) -> bool {
        self.states.get(&(entity, cid)).is_none_or(|s| s.enabled)
    }

    /// Set the instance's per-attachment enabled flag (creating the entry if
    /// absent). A pure bit flip: the `OnEnable`/`OnDisable` transition it
    /// implies fires at the next update pass, not here.
    pub(crate) fn set_enabled(&mut self, entity: Entity, cid: ComponentTypeId, enabled: bool) {
        self.states.entry((entity, cid)).or_default().enabled = enabled;
    }

    /// Whether this instance's `Start` has already run.
    pub(crate) fn is_started(&self, entity: Entity, cid: ComponentTypeId) -> bool {
        self.states.get(&(entity, cid)).is_some_and(|s| s.started)
    }

    /// Mark this instance started (idempotent).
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

    /// Record that this instance just crossed an enable/disable transition
    /// (creating the entry if absent - a clone's first `OnEnable`).
    pub(crate) fn set_lifecycle_active(
        &mut self,
        entity: Entity,
        cid: ComponentTypeId,
        active: bool,
    ) {
        self.states
            .entry((entity, cid))
            .or_default()
            .lifecycle_active = active;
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

/// One buffered [`NativeScriptStates`] write from a declared node's pass,
/// applied at the flush barrier by [`apply_state_writes`].
pub(crate) struct DeferredStateWrite {
    pub(crate) entity: Entity,
    pub(crate) cid: ComponentTypeId,
    pub(crate) kind: StateWriteKind,
}

/// Which flag a [`DeferredStateWrite`] sets.
pub(crate) enum StateWriteKind {
    /// A `set_script_enabled` a declared callback issued.
    Enabled(bool),
    /// A transition sub-pass `lifecycle_active` advance.
    LifecycleActive(bool),
    /// A checkpoint `started` advance. The node decides *during* its pass, from
    /// its own started-set, and mirrors the answer here so the one table every
    /// out-of-pass consumer reads - the application-signal runner, above all -
    /// says the same thing for a declared type as for an exclusive one.
    Started,
}

/// Apply buffered state writes at a flush barrier, in buffer order. Writes for
/// an entity a *preceding* node's flush already despawned are dropped (its
/// teardown pruned the entry; re-creating one would leak a dead key).
pub(crate) fn apply_state_writes(world: &mut World, writes: Vec<DeferredStateWrite>) {
    let live: Vec<DeferredStateWrite> = writes
        .into_iter()
        .filter(|w| world.is_alive(w.entity))
        .collect();
    if live.is_empty() {
        return;
    }
    let states = states_mut(world);
    for write in live {
        match write.kind {
            StateWriteKind::Enabled(enabled) => {
                states.set_enabled(write.entity, write.cid, enabled)
            }
            StateWriteKind::LifecycleActive(active) => {
                states.set_lifecycle_active(write.entity, write.cid, active)
            }
            StateWriteKind::Started => states.mark_started(write.entity, write.cid),
        }
    }
}

#[cfg(feature = "std")]
thread_local! {
    /// The declared arm's `set_script_enabled` buffer. A declared callback runs
    /// on a worker thread with no write path to [`NativeScriptStates`], so its
    /// toggle is pushed here; the owning node drains this queue after its pass
    /// (the whole pass runs on one worker) and applies it at the flush barrier.
    static DECLARED_TOGGLES: RefCell<Vec<DeferredStateWrite>> = const { RefCell::new(Vec::new()) };
}

#[cfg(feature = "std")]
fn with_declared_toggles<R>(f: impl FnOnce(&RefCell<Vec<DeferredStateWrite>>) -> R) -> R {
    DECLARED_TOGGLES.with(f)
}

#[cfg(not(feature = "std"))]
/// With std off the queue is process-global: the declared pass runs on the
/// sequential executor in the engine's one execution context, so the worker
/// thread that runs the pass and the process coincide.
static DECLARED_TOGGLES: acacia_core::__private::sync::Mutex<RefCell<Vec<DeferredStateWrite>>> =
    acacia_core::__private::sync::Mutex::new(RefCell::new(Vec::new()));

#[cfg(not(feature = "std"))]
fn with_declared_toggles<R>(f: impl FnOnce(&RefCell<Vec<DeferredStateWrite>>) -> R) -> R {
    let guard = DECLARED_TOGGLES.lock();
    f(&guard)
}

/// Buffer a declared callback's `set_script_enabled` on this worker thread.
pub(crate) fn push_declared_toggle(entity: Entity, cid: ComponentTypeId, enabled: bool) {
    with_declared_toggles(|queue| {
        let mut queue = queue.borrow_mut();
        queue.push(DeferredStateWrite {
            entity,
            cid,
            kind: StateWriteKind::Enabled(enabled),
        })
    });
}

pub(crate) struct DeclaredToggleScope {
    checkpoint: usize,
    committed: bool,
}

impl DeclaredToggleScope {
    pub(crate) fn enter() -> Self {
        Self {
            checkpoint: with_declared_toggles(|queue| queue.borrow().len()),
            committed: false,
        }
    }

    pub(crate) fn commit_and_take(mut self) -> Vec<DeferredStateWrite> {
        let writes = with_declared_toggles(|queue| queue.borrow_mut().split_off(self.checkpoint));
        self.committed = true;
        writes
    }
}

impl Drop for DeclaredToggleScope {
    fn drop(&mut self) {
        if !self.committed {
            with_declared_toggles(|queue| queue.borrow_mut().truncate(self.checkpoint));
        }
    }
}
