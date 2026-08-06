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
//! # Soundness
//!
//! A declared node reaches the world only through a gated [`UnsafeWorldCell`]
//! projection ([`crate::ctx::ScriptCtx`]'s declared arm): it forms no `&World` /
//! `&mut World`, borrows exactly the declared columns/resources plus the implicit
//! `&mut self` column, and the scheduler guarantees no conflicting worker runs
//! concurrently. An out-of-view reach panics crudely and is caught by the
//! per-callback [`invoke_callback_declared`] panic isolation - never UB. The
//! per-type started-set is a node-private `Arc<Mutex<HashSet<Entity>>>` (not the
//! shared [`NativeScriptStates`](crate::lifecycle) resource, whose write would
//! serialize every declared node against every other); it is shared only among the
//! three stage nodes of *one* type, which live in three different phases and so
//! never touch it concurrently.

use std::any::TypeId;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_ecs::{
    Access, ComponentTypeId, Disabled, DisabledByParent, Entity, ExecutionPlacement, Schedule,
    System, UnsafeWorldCell, World,
};
use acacia_scripting_core::script_commands::{self, apply_core_commands, CoreCommand};
use acacia_scripting_core::time::TimeResource;

use crate::abi::CallbackThunk;
use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::ScriptSeams;
use crate::invoke::{invoke_callback_declared, DeferredScope, FrameTiming};
use crate::mask::Callback;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::schedule::{
    declared_script_fixed_update_key, declared_script_late_update_key, declared_script_update_key,
    NATIVE_SCRIPT_FIXED_UPDATE_PHASE, NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_UPDATE_PHASE,
};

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
            DeclaredStage::Update => unsafe { self.run_update(world, &seams, timing) },
            DeclaredStage::FixedUpdate | DeclaredStage::LateUpdate => unsafe {
                self.run_tick(world, &seams, timing)
            },
        }
        drop(scope);
        // Move this worker's buffered commands onto the node: worker thread-locals
        // are per-thread, and the flush barrier runs on the schedule thread, which
        // cannot read this worker's queue.
        self.pending.extend(script_commands::take_commands());
    }

    fn initialize(&mut self, _world: &mut World) {}

    fn flush_commands(&mut self, world: &mut World) -> bool {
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
    /// The fused `Start` -> checkpoint -> `Update` pass, mirroring
    /// [`crate::runners::run_native_update`] over the declared view.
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
    ) {
        // Active instances, ascending entity index - the deterministic order.
        // SAFETY: forwarded from this method's contract.
        let active = unsafe { self.active_instances(cell) };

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
    }

    /// The `FixedUpdate` / `LateUpdate` tick pass: fire the stage thunk for every
    /// active *and started* instance, mirroring [`crate::runners`]'s tick stage.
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
        for &entity in &active {
            if !started.contains(&entity) {
                continue;
            }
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

    /// The active-in-hierarchy instances of `self.cid`, ascending by entity index
    /// (the deterministic per-type dispatch order).
    ///
    /// # Safety
    ///
    /// `cell` wraps the live world; `self.access` declares
    /// `world_structural_allocation_read` (serializing this node against any
    /// structural writer, so no table moves under the scan) and reads of the two
    /// hierarchy-gate columns.
    unsafe fn active_instances(&self, cell: UnsafeWorldCell<'_>) -> Vec<Entity> {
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

/// Build a declared node's [`Access`]: the script's resolved access (declared
/// reads/writes plus the implicit `&mut self` write) widened with the read-only
/// data the runner itself touches - `TimeResource`, the two hierarchy-gate
/// components, and the entity-allocator / structural-allocation reads its liveness
/// and archetype scans need.
///
/// Every widening is a **read**, so it can only serialize this node against a
/// *writer* of that data (always a world-exclusive system, already a barrier),
/// never against another declared reader - parallelism between disjoint declared
/// types is preserved. Each add is guarded against a script that (pathologically)
/// already declared a write to the same id, since [`Access::add_component_read`] /
/// [`Access::add_resource_read`] panic on a read-after-write.
fn build_declared_node_access(
    resolved: &Access,
    disabled_cid: ComponentTypeId,
    dbp_cid: ComponentTypeId,
) -> Access {
    let mut access = resolved.clone();

    let time = TypeId::of::<TimeResource>();
    if !access.resource_writes().contains(&time) {
        access.add_resource_read(time);
    }

    for cid in [disabled_cid, dbp_cid] {
        if !access.component_writes().contains(&cid) {
            access.add_component_read(cid);
        }
    }

    access.add_entity_allocator_read();
    access.add_world_structural_allocation_read();
    access
}

/// Assemble one [`DeclaredScriptNode`] for `stage` from a script entry's parts.
#[allow(clippy::too_many_arguments)]
fn make_node(
    entry: &ScriptTypeEntry,
    stage: DeclaredStage,
    cid: ComponentTypeId,
    access: Access,
    started: StartedSet,
    disabled_cid: ComponentTypeId,
    dbp_cid: ComponentTypeId,
    allowlists: Allowlists,
) -> DeclaredScriptNode {
    let suffix = match stage {
        DeclaredStage::Update => "update",
        DeclaredStage::FixedUpdate => "fixed_update",
        DeclaredStage::LateUpdate => "late_update",
    };
    DeclaredScriptNode {
        name: format!("{}::{suffix}", entry.name().as_str()),
        stage,
        cid,
        access,
        start_thunk: entry.callback(Callback::Start),
        update_thunk: entry.callback(Callback::Update),
        tick_thunk: match stage {
            DeclaredStage::Update => None,
            DeclaredStage::FixedUpdate => entry.callback(Callback::FixedUpdate),
            DeclaredStage::LateUpdate => entry.callback(Callback::LateUpdate),
        },
        started,
        disabled_cid,
        dbp_cid,
        allowlists,
        pending: Vec::new(),
    }
}

#[cfg(test)]
mod tests;

/// Install a per-stage, [`Access`]-carrying schedule node for every *declared*
/// script type, so declared scripts run concurrently over their declared views.
/// Returns the number of nodes installed.
///
/// Undeclared (exclusive) scripts are untouched: the world-exclusive stage runners
/// still drive them, and [`crate::runners`] filters those runners to exclusive
/// types only, so a declared type is never run twice.
///
/// Called at boot wiring, after [`resolve_script_access`](crate::access) has
/// resolved every declared type's access. Idempotent per (type, stage): each node
/// has a stable [`ScheduleNodeKey`](acacia_ecs::ScheduleNodeKey) (namespace per
/// stage, keyed by the script's globally-unique type id), so a re-install upserts
/// rather than duplicates.
///
/// Nodes are installed in ascending `(execution_order, script type id)` order -
/// the same key the exclusive runners sort by - which fixes their registration
/// order and hence the deterministic order the flush barrier applies their
/// buffered commands (see the module docs).
pub fn install_declared_script_nodes(
    schedule: &mut Schedule,
    registry: &NativeScriptRegistry,
) -> usize {
    let disabled_cid = ComponentTypeId::of::<Disabled>();
    let dbp_cid = ComponentTypeId::of::<DisabledByParent>();
    let allowlists = Allowlists::from_registry(registry);

    let mut declared: Vec<&ScriptTypeEntry> = registry
        .iter()
        .filter(|e| e.resolved_access().is_some() && e.component_type_id().is_some())
        .collect();
    declared.sort_by_key(|e| (e.execution_order(), e.type_id().0));

    let mut installed = 0;
    for entry in declared {
        let cid = entry
            .component_type_id()
            .expect("filtered to a registered column above");
        let resolved = entry
            .resolved_access()
            .expect("filtered to a resolved access above");
        let node_access = build_declared_node_access(resolved, disabled_cid, dbp_cid);
        let started: StartedSet = Arc::new(Mutex::new(HashSet::new()));

        let has_start = entry.callback(Callback::Start).is_some();
        let has_update = entry.callback(Callback::Update).is_some();
        let has_fixed = entry.callback(Callback::FixedUpdate).is_some();
        let has_late = entry.callback(Callback::LateUpdate).is_some();

        // Update node: for every declared type with ANY tick callback, so a
        // tick-only type still gets its started bookkeeping advanced (mirrors
        // `collect_update_plan`'s `has_tick_callback` inclusion).
        if has_start || has_update || has_fixed || has_late {
            let node = make_node(
                entry,
                DeclaredStage::Update,
                cid,
                node_access.clone(),
                started.clone(),
                disabled_cid,
                dbp_cid,
                allowlists.clone(),
            );
            schedule.upsert_boxed_system(
                NATIVE_SCRIPT_UPDATE_PHASE,
                declared_script_update_key(entry.type_id().0),
                DECLARED_UPDATE_SET,
                ExecutionPlacement::AnyWorker,
                Box::new(node),
            );
            installed += 1;
        }

        if has_fixed {
            let node = make_node(
                entry,
                DeclaredStage::FixedUpdate,
                cid,
                node_access.clone(),
                started.clone(),
                disabled_cid,
                dbp_cid,
                allowlists.clone(),
            );
            schedule.upsert_boxed_system(
                NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
                declared_script_fixed_update_key(entry.type_id().0),
                DECLARED_FIXED_SET,
                ExecutionPlacement::AnyWorker,
                Box::new(node),
            );
            installed += 1;
        }

        if has_late {
            let node = make_node(
                entry,
                DeclaredStage::LateUpdate,
                cid,
                node_access,
                started,
                disabled_cid,
                dbp_cid,
                allowlists.clone(),
            );
            schedule.upsert_boxed_system(
                NATIVE_SCRIPT_LATE_UPDATE_PHASE,
                declared_script_late_update_key(entry.type_id().0),
                DECLARED_LATE_SET,
                ExecutionPlacement::AnyWorker,
                Box::new(node),
            );
            installed += 1;
        }
    }
    installed
}
