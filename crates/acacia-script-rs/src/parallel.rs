//! The access-carrying parallel runner for *declared* Rust scripts.
//!
//! A script that declares access (`#[script(access(..))]`, resolved to an
//! [`Access`] in [`crate::access`]) does not have to run in the world-exclusive
//! stage runners ([`crate::runners`]). Instead each declared type gets its own
//! per-stage schedule *node* ([`DeclaredScriptNode`]) that carries that
//! [`Access`], so the executor can dispatch it **concurrently** with any system
//! whose access does not conflict - two declared scripts over disjoint views run
//! on different threads at the same time.
//!
//! # Real parallelism, not classification
//!
//! The concurrency is real, not merely "declared safe". The executor runs a
//! `(Declared, AnyWorker)` node through `rayon`'s `scope.spawn`
//! (`schedule::executor::run::spawn_parallel_node`): two non-conflicting declared
//! nodes that become ready together are spawned as two rayon tasks and execute on
//! two worker threads. Conflicting nodes get a dependency edge from access
//! [`conflicts_with`](Access) and are serialized by the scheduler's normal rules
//! (write/write, read/write, write/read conflict; read/read never does).
//!
//! # The exclusive tail is the flush barrier
//!
//! Every phase still installs its world-exclusive stage runner
//! ([`crate::runners`]), which drives the *undeclared* scripts. A world-exclusive
//! node is a full barrier that depends on every prior node in the phase, and the
//! executor sorts all `Declared` nodes ahead of every `WorldExclusive` one
//! (`access_priority`). So within a phase the declared nodes all run (in
//! parallel), then the executor flushes their deferred commands, then the
//! exclusive tail runner runs. That flush point is where a declared node applies
//! the structural commands its callbacks buffered.
//!
//! # Deferred-command ordering (deterministic, documented)
//!
//! Each declared node dispatches inside a [`DeferredScope`], so every structural
//! command its callbacks issue is buffered - on the *worker thread's* thread-local
//! queue - and applied later, exactly like the exclusive runner defers. At the end
//! of its `run_unsafe` the node moves that worker-local queue into its own
//! [`pending`](DeclaredScriptNode) buffer (worker thread-locals are per-thread; the
//! schedule-thread flush barrier cannot read another thread's queue). At the
//! barrier the executor calls each declared node's
//! [`flush_commands`](System::flush_commands) **in registration order**, and the
//! nodes are installed in ascending `(execution_order, script type id)` order, so:
//!
//! - declared commands apply in ascending `(execution_order, script type id)`
//!   order;
//! - within a type, in the order the callbacks ran - all `Start`-pass commands
//!   before the `Update`-pass commands, each in ascending entity index;
//! - the exclusive tail runner (undeclared scripts) then runs and applies its own
//!   commands after.
//!
//! # Lifecycle bits: read in the window, written at the barrier
//!
//! A declared node gates exactly as the exclusive runners do - on
//! `enabled && active in hierarchy` - and fires the same transition sub-pass at
//! the head of its update pass (see [`crate::runners`]). It *reads*
//! [`NativeScriptStates`](crate::lifecycle) through a declared resource read, but
//! it cannot write it: two of its write paths (the transition sub-pass's
//! `lifecycle_active` advance, and any `set_script_enabled` a callback issued)
//! are buffered as [`DeferredStateWrite`]s and applied at the flush barrier,
//! ahead of the node's structural commands so a same-barrier despawn's teardown
//! reads post-pass bits. A callback's toggle rides the lifecycle module's
//! worker-thread-local queue - the whole pass runs on one worker, so draining it
//! after the pass yields exactly this pass's toggles.
//!
//! One divergence from the exclusive arm follows: because the toggle is invisible
//! until the barrier, this arm does **not** re-read the enabled bit mid-pass. A
//! declared script that disables itself keeps ticking for the rest of the pass and
//! is gated from the next one on.
//!
//! # Soundness
//!
//! A declared node reaches the world only through a gated [`UnsafeWorldCell`]
//! projection ([`crate::ctx::ScriptCtx`]'s declared arm): it forms no `&World` /
//! `&mut World`, borrows exactly the declared columns/resources plus the implicit
//! `&mut self` column, and the scheduler guarantees no conflicting worker runs
//! concurrently. An out-of-view reach panics crudely and is caught by the
//! per-callback [`invoke_callback_declared`] panic isolation - never UB. The
//! node's own reads are widened into its access the same way (see
//! `build_declared_node_access`), including the shared
//! [`NativeScriptStates`](crate::lifecycle) resource: a *read* only serializes it
//! against a writer of that resource, and every writer is world-exclusive or runs
//! at a barrier, so declared nodes still run concurrently with each other. The
//! per-type started-set is a node-private `Arc<Mutex<HashSet<Entity>>>` (not that
//! resource, whose write would serialize every declared node against every other);
//! it is shared only among the three stage nodes of *one* type, which live in
//! three different phases and so never touch it concurrently.

mod install;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_ecs::{
    Access, ComponentTypeId, DisabledByParent, Entity, System, UnsafeWorldCell, World,
};
use acacia_scripting_core::script_commands::{self, apply_core_commands, CoreCommand};

use crate::abi::CallbackThunk;
use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::ScriptSeams;
use crate::invoke::{invoke_callback_declared, DeferredScope, FrameTiming};
use crate::lifecycle::{
    apply_state_writes, take_declared_toggles, DeferredStateWrite, NativeScriptStates,
    StateWriteKind,
};
use crate::mask::Callback;
use crate::registry::NativeScriptRegistry;

pub use install::install_declared_script_nodes;

/// Schedule set labels for the declared parallel nodes, one per stage. Distinct
/// from the exclusive runners' sets, so the two never share a set.
const DECLARED_UPDATE_SET: &str = "acacia_native_scripts_declared_update";
const DECLARED_FIXED_SET: &str = "acacia_native_scripts_declared_fixed";
const DECLARED_LATE_SET: &str = "acacia_native_scripts_declared_late";

/// The per-type started-set shared by a declared type's three stage nodes. It is
/// node-private (never the shared `NativeScriptStates` resource), so no two
/// declared nodes serialize on it. See the module docs.
type StartedSet = Arc<Mutex<HashSet<Entity>>>;

/// Which stage a [`DeclaredScriptNode`] drives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeclaredStage {
    /// The fused `Start` -> checkpoint -> `Update` pass (mirrors
    /// [`crate::runners::run_native_update`]).
    Update,
    /// The `FixedUpdate` tick pass.
    FixedUpdate,
    /// The `LateUpdate` tick pass.
    LateUpdate,
}

/// The host's script-facing allowlists, carried together so a node rebuilds
/// *every* identity seam per pass and a new axis cannot be forgotten at one of
/// the three node-construction sites.
#[derive(Clone)]
struct Allowlists {
    resources: Arc<ResourceAccessRegistry>,
    events: Arc<EventAccessRegistry>,
}

impl Allowlists {
    /// The allowlists a registry currently exposes.
    fn from_registry(registry: &NativeScriptRegistry) -> Self {
        Self {
            resources: registry.resource_access().clone(),
            events: registry.event_access().clone(),
        }
    }

    /// Fresh per-pass identity seams over these allowlists.
    fn seams(&self) -> ScriptSeams {
        ScriptSeams::new(self.resources.clone(), self.events.clone())
    }
}

/// One declared script type's per-stage, [`Access`]-carrying schedule node.
///
/// It is a [`System`] the executor can dispatch concurrently: its
/// [`access`](System::access) is the script's resolved declared access widened
/// with the read-only infrastructure the runner itself touches (see
/// [`build_declared_node_access`]), and its [`run_unsafe`](System::run_unsafe)
/// iterates the script's blob column, invoking callbacks over the declared view
/// only. Every field is `Send + Sync`, so it is a valid `Box<dyn System>`.
pub struct DeclaredScriptNode {
    /// Diagnostic name (`<script>::<stage>`).
    name: String,
    /// The stage this node drives.
    stage: DeclaredStage,
    /// The script's own blob-column id (the implicit `&mut self` write column).
    cid: ComponentTypeId,
    /// The access the scheduler enforces while this node runs.
    access: Access,
    /// The `OnEnable` thunk, if the script implements it (update stage only -
    /// the transition sub-pass lives at the head of the update pass).
    enable_thunk: Option<CallbackThunk>,
    /// The `OnDisable` thunk, if the script implements it (update stage only).
    disable_thunk: Option<CallbackThunk>,
    /// The `Start` thunk, if the script implements it (update stage only).
    start_thunk: Option<CallbackThunk>,
    /// The `Update` thunk, if the script implements it (update stage only).
    update_thunk: Option<CallbackThunk>,
    /// The stage tick thunk for a `FixedUpdate` / `LateUpdate` node.
    tick_thunk: Option<CallbackThunk>,
    /// The per-type started-set shared with this type's other stage nodes.
    started: StartedSet,
    /// Host-consistent id of the `Disabled` marker (own-row activeness gate).
    disabled_cid: ComponentTypeId,
    /// Host-consistent id of the `DisabledByParent` derived flag.
    dbp_cid: ComponentTypeId,
    /// The host's script-facing allowlists, from which this node rebuilds its
    /// per-pass seams. Owned (`Arc`s) because the node runs on a worker thread
    /// with no access to the shared registry.
    allowlists: Allowlists,
    /// Structural commands this node's callbacks buffered, drained at the barrier.
    pending: Vec<CoreCommand>,
    /// Lifecycle-table writes this node's pass produced (transition advances and
    /// callback toggles), applied at the barrier before `pending`.
    pending_states: Vec<DeferredStateWrite>,
}

impl System for DeclaredScriptNode {
    fn name(&self) -> &str {
        &self.name
    }

    fn access(&self) -> &Access {
        &self.access
    }

    unsafe fn run_unsafe(&mut self, world: UnsafeWorldCell<'_>) {
        // Fresh per-pass identity seams. `ScriptSeams` is interior-mutable (hence
        // not stored on this `Send + Sync` node); the exclusive runners rebuild it
        // per pass too.
        let seams = self.allowlists.seams();
        // One deferred window for the whole pass: every structural command a
        // callback issues rides this worker thread's thread-local queue and is
        // applied at the flush barrier, never mid-pass.
        let scope = DeferredScope::enter();
        // SAFETY: `TimeResource` is declared readable in `self.access` (see
        // `build_declared_node_access`), so no worker writes it concurrently;
        // `world` wraps the live world.
        let timing = unsafe { FrameTiming::read_cell(world) };
        match self.stage {
            // SAFETY: `world` wraps the live world and `self.access` is the access
            // the executor is enforcing, so this node is the unique writer of
            // `self.cid` and every declared write column; `seams` is live.
            DeclaredStage::Update => {
                let writes = unsafe { self.run_update(world, &seams, timing) };
                self.pending_states.extend(writes);
            }
            DeclaredStage::FixedUpdate | DeclaredStage::LateUpdate => unsafe {
                self.run_tick(world, &seams, timing)
            },
        }
        drop(scope);
        // Move this worker's buffered commands onto the node: worker thread-locals
        // are per-thread, and the flush barrier runs on the schedule thread, which
        // cannot read this worker's queue.
        self.pending.extend(script_commands::take_commands());
        // Same reasoning for the lifecycle toggles a callback issued: the whole
        // pass ran on this worker, so its queue holds exactly this pass's toggles.
        self.pending_states.extend(take_declared_toggles());
    }

    fn initialize(&mut self, _world: &mut World) {}

    fn flush_commands(&mut self, world: &mut World) -> bool {
        // Lifecycle bits first: a structural command below may despawn an entity,
        // and that teardown must read this pass's `lifecycle_active`, not the
        // pre-pass one. Applied unconditionally of `pending`, which may be empty
        // while state writes are not.
        if !self.pending_states.is_empty() {
            apply_state_writes(world, std::mem::take(&mut self.pending_states));
        }
        if self.pending.is_empty() {
            return false;
        }
        let commands = std::mem::take(&mut self.pending);
        apply_core_commands(world, commands);
        // One deterministic pass; any observer spillover pushed to the schedule
        // thread-local during apply drains at the exclusive tail runner's own
        // `flush_core_commands`, which runs at this same barrier.
        false
    }
}

impl DeclaredScriptNode {
    /// The fused transitions -> `Start` -> checkpoint -> `Update` pass, mirroring
    /// [`crate::runners::run_native_update`] over the declared view. Returns the
    /// lifecycle-table writes the pass produced, for the flush barrier.
    ///
    /// # Safety
    ///
    /// `cell` wraps the live world; `self.access` is the access the executor is
    /// enforcing (making this node the unique writer of `self.cid` and every
    /// declared write column); `seams` is live.
    unsafe fn run_update(
        &self,
        cell: UnsafeWorldCell<'_>,
        seams: &ScriptSeams,
        timing: FrameTiming,
    ) -> Vec<DeferredStateWrite> {
        let mut writes = Vec::new();

        // Plan the pass under one shared read of the lifecycle table, released
        // before any callback runs. Entities ascending by index - the
        // deterministic order - and the *whole* column, so an instance that just
        // went inactive is still seen and owed its `OnDisable`.
        // SAFETY: forwarded from this method's contract.
        let column = unsafe { self.column_entities(cell) };
        let mut transitions: Vec<(Entity, bool)> = Vec::new();
        let mut active: Vec<Entity> = Vec::new();
        {
            // SAFETY: `NativeScriptStates` is declared readable in `self.access`
            // (see `build_declared_node_access`), so no worker writes it during
            // this parallel window - every writer is world-exclusive or applies at
            // a barrier; `cell` wraps the live world.
            let states = unsafe { cell.get_resource::<NativeScriptStates>() };
            for &entity in &column {
                let enabled = states.is_none_or(|s| s.is_enabled(entity, self.cid));
                // SAFETY: liveness/gate reads are declared; see `is_active`.
                let effective = enabled && unsafe { self.is_active(cell, entity) };
                let was = states.is_some_and(|s| s.is_lifecycle_active(entity, self.cid));
                if effective != was {
                    transitions.push((entity, effective));
                }
                if effective {
                    active.push(entity);
                }
            }
        }

        // Sub-pass 0 - enable/disable transitions. The `lifecycle_active` advance
        // is buffered whether or not a callback exists, so teardown's `OnDisable`
        // pairing stays exact for types implementing neither.
        for (entity, now_effective) in transitions {
            let (thunk, cb) = match now_effective {
                true => (self.enable_thunk, Callback::OnEnable),
                false => (self.disable_thunk, Callback::OnDisable),
            };
            if let Some(thunk) = thunk {
                // SAFETY: `invoke_callback_declared`'s contract - `cell`/`access`/
                // `seams` live and correctly scoped - holds by this method's own.
                unsafe {
                    invoke_callback_declared(
                        cell,
                        &self.access,
                        seams,
                        entity,
                        self.cid,
                        thunk,
                        timing,
                        &self.name,
                        cb,
                    );
                }
            }
            writes.push(DeferredStateWrite {
                entity,
                cid: self.cid,
                kind: StateWriteKind::LifecycleActive(now_effective),
            });
        }

        // Sub-pass 1 - `Start`, over unstarted active instances. Fires once each.
        if let Some(start) = self.start_thunk {
            for entity in self.unstarted(&active) {
                // SAFETY: `invoke_callback_declared`'s contract - `cell`/`access`/
                // `seams` live and correctly scoped - holds by this method's own.
                unsafe {
                    invoke_callback_declared(
                        cell,
                        &self.access,
                        seams,
                        entity,
                        self.cid,
                        start,
                        timing,
                        &self.name,
                        Callback::Start,
                    );
                }
            }
        }

        // Checkpoint - mark every active instance started. Advances tick-only
        // types (which never enter the Start/Update sub-passes) and ensures a
        // just-started instance is `started` before its first `Update` below.
        // SAFETY: `cell` wraps the live world (used only for liveness pruning).
        unsafe { self.mark_all_started(cell, &active) };

        // Sub-pass 2 - `Update`, over every active instance (all now started).
        if let Some(update) = self.update_thunk {
            for &entity in &active {
                // SAFETY: as the `Start` sub-pass above.
                unsafe {
                    invoke_callback_declared(
                        cell,
                        &self.access,
                        seams,
                        entity,
                        self.cid,
                        update,
                        timing,
                        &self.name,
                        Callback::Update,
                    );
                }
            }
        }

        writes
    }

    /// The `FixedUpdate` / `LateUpdate` tick pass: fire the stage thunk for every
    /// effective *and started* instance, mirroring [`crate::runners`]'s tick
    /// stage.
    ///
    /// # Safety
    ///
    /// Same contract as [`Self::run_update`].
    unsafe fn run_tick(&self, cell: UnsafeWorldCell<'_>, seams: &ScriptSeams, timing: FrameTiming) {
        let Some(tick) = self.tick_thunk else {
            return;
        };
        let cb = match self.stage {
            DeclaredStage::FixedUpdate => Callback::FixedUpdate,
            DeclaredStage::LateUpdate => Callback::LateUpdate,
            // An `Update`-stage node never carries a tick thunk.
            DeclaredStage::Update => return,
        };
        // SAFETY: forwarded from this method's contract.
        let active = unsafe { self.active_instances(cell) };
        let started = self.started_snapshot();
        // Resolve the eligible instances under one shared read of the lifecycle
        // table, done with before any callback runs.
        let due: Vec<Entity> = {
            // SAFETY: `NativeScriptStates` is declared readable in `self.access`;
            // see the same read in `run_update`.
            let states = unsafe { cell.get_resource::<NativeScriptStates>() };
            active
                .into_iter()
                .filter(|entity| started.contains(entity))
                .filter(|&entity| states.is_none_or(|s| s.is_enabled(entity, self.cid)))
                .collect()
        };
        for &entity in &due {
            // SAFETY: as in `run_update`.
            unsafe {
                invoke_callback_declared(
                    cell,
                    &self.access,
                    seams,
                    entity,
                    self.cid,
                    tick,
                    timing,
                    &self.name,
                    cb,
                );
            }
        }
    }

    /// Every instance of `self.cid`, ascending by entity index (the deterministic
    /// per-type dispatch order) - no activity filter, so a hierarchy-inactive
    /// instance is still seen and can be owed an `OnDisable` transition.
    ///
    /// # Safety
    ///
    /// `cell` wraps the live world; `self.access` declares
    /// `world_structural_allocation_read`, serializing this node against any
    /// structural writer, so no table moves under the scan.
    unsafe fn column_entities(&self, cell: UnsafeWorldCell<'_>) -> Vec<Entity> {
        let mut entities = Vec::new();
        // SAFETY: a shared projection of the archetype set, immutable during the
        // parallel window (declared structural read; a structural writer would be
        // a serialized world-exclusive system).
        let archetypes = unsafe { cell.archetypes() };
        for table in archetypes.tables_iter() {
            if table.has_component(self.cid) {
                entities.extend_from_slice(table.entities());
            }
        }
        entities.sort_by_key(|e| e.index());
        entities
    }

    /// The active-in-hierarchy instances of `self.cid`, ascending by entity index.
    ///
    /// # Safety
    ///
    /// As [`Self::column_entities`], plus `self.access` declares reads of the two
    /// hierarchy-gate columns.
    unsafe fn active_instances(&self, cell: UnsafeWorldCell<'_>) -> Vec<Entity> {
        // SAFETY: forwarded from this method's contract.
        let mut entities = unsafe { self.column_entities(cell) };
        // SAFETY: liveness/gate reads are declared; see `is_active`.
        entities.retain(|&e| unsafe { self.is_active(cell, e) });
        entities
    }

    /// Whether `entity` is active in the hierarchy, mirroring
    /// [`acacia_ecs::World::is_active_in_hierarchy`] over the declared cell: alive,
    /// no own `Disabled` marker, and not `DisabledByParent(true)`.
    ///
    /// # Safety
    ///
    /// `cell` wraps the live world; `self.access` declares `entity_allocator_read`
    /// and reads of `self.disabled_cid` / `self.dbp_cid`.
    unsafe fn is_active(&self, cell: UnsafeWorldCell<'_>, entity: Entity) -> bool {
        // SAFETY: `entity_allocator_read` is declared, serializing against any
        // allocator writer, so reading the allocator through the cell is sound.
        if !unsafe { cell.is_alive(entity) } {
            return false;
        }
        // SAFETY: `disabled_cid` read is declared.
        if unsafe { cell.has_component_by_id(entity, self.disabled_cid) } {
            return false;
        }
        // SAFETY: `dbp_cid` read is declared; the projected pointer addresses a
        // live `DisabledByParent` element for `entity` (the module seam guarantees
        // `dbp_cid` is that column).
        if let Some(ptr) = unsafe { cell.get_component_ptr_by_id(entity, self.dbp_cid) } {
            if unsafe { (*ptr.cast::<DisabledByParent>()).0 } {
                return false;
            }
        }
        true
    }

    /// The subset of `active` not yet in the started-set.
    fn unstarted(&self, active: &[Entity]) -> Vec<Entity> {
        let started = self.lock_started();
        active
            .iter()
            .copied()
            .filter(|entity| !started.contains(entity))
            .collect()
    }

    /// A snapshot of the started-set (so the lock is not held across callbacks).
    fn started_snapshot(&self) -> HashSet<Entity> {
        self.lock_started().clone()
    }

    /// Mark every entity in `active` started, first pruning entries whose entity
    /// is no longer alive so a long-lived world does not accumulate dead keys. (A
    /// reincarnated index carries a new generation, so a stale key never
    /// false-matches; pruning only bounds the set.)
    ///
    /// # Safety
    ///
    /// `cell` wraps the live world; `entity_allocator_read` is declared.
    unsafe fn mark_all_started(&self, cell: UnsafeWorldCell<'_>, active: &[Entity]) {
        let mut started = self.lock_started();
        // SAFETY: `entity_allocator_read` is declared (see `is_active`).
        started.retain(|&e| unsafe { cell.is_alive(e) });
        started.extend(active.iter().copied());
    }

    /// Lock the started-set, recovering from a poisoned lock. The set is plain
    /// data a panic cannot leave logically torn, and no callback runs while it is
    /// held, so recovery is sound and keeps one bad frame from wedging later ones.
    fn lock_started(&self) -> MutexGuard<'_, HashSet<Entity>> {
        self.started
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

#[cfg(test)]
mod tests;
