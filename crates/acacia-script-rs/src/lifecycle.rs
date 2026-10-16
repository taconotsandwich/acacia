//! Native-script lifecycle bookkeeping; component enable state lives in the ECS.

use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU64, Ordering};

static NEXT_ATTACHMENT_ID: AtomicU64 = AtomicU64::new(1);

fn next_attachment_identity() -> u64 {
    NEXT_ATTACHMENT_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .expect("native script attachment identity exhausted")
}

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

use crate::ctx::ScriptSeams;
use crate::invoke::FrameTiming;
use crate::transitions;

/// The per-instance lifecycle bookkeeping bits a script column cannot hold.
#[derive(Clone, Copy, Debug)]
struct InstanceState {
    identity: u64,
    /// Set once the update runner has run this instance's `Start` sub-pass.
    started: bool,
    /// Whether the instance is lifecycle-active - `true` exactly when its last
    /// enable/disable transition was an `OnEnable`. Gates the next `OnDisable`.
    lifecycle_active: bool,
}

/// A lazily-created entry (one that never went through attach - a runtime
/// clone) is unstarted and not yet lifecycle-active. Its ECS bit determines
/// whether the next update pass owes it `OnEnable` and `Start`.
impl Default for InstanceState {
    fn default() -> Self {
        Self {
            identity: next_attachment_identity(),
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
    pending_enables: Vec<(Entity, ComponentTypeId, bool)>,
}

impl Resource for NativeScriptStates {}

impl NativeScriptStates {
    pub fn attachment_identity(&self, entity: Entity, component: ComponentTypeId) -> Option<u64> {
        self.states
            .get(&(entity, component))
            .map(|state| state.identity)
    }

    pub(crate) fn remove_instance(&mut self, entity: Entity, component: ComponentTypeId) {
        self.states.remove(&(entity, component));
    }

    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed an instance before attach callbacks. The attach pass raises
    /// `lifecycle_active` after its `OnEnable` gate resolves.
    pub(crate) fn seed_attached(&mut self, entity: Entity, cid: ComponentTypeId) {
        self.states.insert(
            (entity, cid),
            InstanceState {
                identity: next_attachment_identity(),
                started: false,
                lifecycle_active: false,
            },
        );
    }

    pub(crate) fn queue_enable(&mut self, entity: Entity, cid: ComponentTypeId, enabled: bool) {
        self.pending_enables.push((entity, cid, enabled));
    }

    /// The last queued toggle for this instance that has not landed yet.
    pub(crate) fn pending_enable(&self, entity: Entity, cid: ComponentTypeId) -> Option<bool> {
        self.pending_enables
            .iter()
            .rev()
            .find(|&&(e, c, _)| e == entity && c == cid)
            .map(|&(_, _, enabled)| enabled)
    }

    pub(crate) fn take_pending_enables(&mut self) -> Vec<(Entity, ComponentTypeId, bool)> {
        core::mem::take(&mut self.pending_enables)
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
///
/// A toggle lands here and fires the transition it causes. A
/// `lifecycle_active` advance re-settles its instance, because an earlier
/// node's toggle may have landed against the value this one replaces.
pub(crate) fn apply_state_writes(
    world: &mut World,
    seams: &ScriptSeams,
    writes: Vec<DeferredStateWrite>,
) {
    let live: Vec<DeferredStateWrite> = writes
        .into_iter()
        .filter(|w| world.is_alive(w.entity))
        .collect();
    if live.is_empty() {
        return;
    }
    let timing = FrameTiming::read(world);
    for write in live {
        match write.kind {
            StateWriteKind::Enabled(enabled) => {
                transitions::land_enable(world, seams, timing, write.entity, write.cid, enabled);
            }
            StateWriteKind::LifecycleActive(active) => {
                states_mut(world).set_lifecycle_active(write.entity, write.cid, active);
                transitions::resettle(world, seams, timing, write.entity, write.cid);
            }
            StateWriteKind::Started => states_mut(world).mark_started(write.entity, write.cid),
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

/// The last toggle a declared callback on this worker buffered for this
/// instance, not yet landed.
pub(crate) fn declared_toggle(entity: Entity, cid: ComponentTypeId) -> Option<bool> {
    with_declared_toggles(|queue| {
        queue
            .borrow()
            .iter()
            .rev()
            .find_map(|write| match write.kind {
                StateWriteKind::Enabled(enabled) if write.entity == entity && write.cid == cid => {
                    Some(enabled)
                }
                _ => None,
            })
    })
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
