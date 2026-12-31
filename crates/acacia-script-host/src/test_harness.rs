//! A world for unit tests of Rust scripts.
//!
//! [`ScriptHarness`] owns a world with every `#[script]` linked into the test
//! binary registered, and runs the host's own passes over it: the attach
//! router, the stage runners, the application-signal runner, despawn teardown
//! and the activity observer. A test attaches a script the way an authored
//! node attaches it, drives its callbacks in engine order, and reaches the
//! world through the [`ScriptCtx`] a callback gets, so it reads and writes
//! components and resources by the names a script uses.
//!
//! A script runs as the engine runs it. Before each frame pass the harness
//! resolves the `#[script(access(..))]` declaration of every declared script
//! attached since the last one, as boot resolves it before the first frame,
//! against the components and resources the test has added by then. A frame
//! pass then runs the engine's phase: the declared scripts as their schedule
//! nodes, over their declared views, so an undeclared reach raises the same
//! `Violation` it raises in a game, then the exclusive runner for the rest.
//!
//! Only the `test-harness` feature compiles this module. A game turns it on
//! in its `[dev-dependencies]`, which no player build reads.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_app::engine::TimeState;
use acacia_app::{App, Time};
use acacia_binary::Table;
use acacia_binary::binary_value::encode_table;
use acacia_core::__private::sync::Mutex;
use acacia_ecs::{
    Children, Component, DEFAULT_FIXED_DELTA_SECS, Entity, Event, ExecutionPlacement, Parent, Phase, PhaseExecutor,
    Resource, World, WorldAccess,
};
use acacia_script_fields::PendingScriptFields;
use acacia_script_time::schedule_sets::{
    NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
};
use acacia_scripting_core::{ScriptTypeId, script_commands};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry, resolve_script_access_of};
use crate::application::run_native_application_signal;
use crate::attach::attach_pending_native_scripts;
use crate::bound::{install_bound_callback_host, remove_bound_callback_host};
use crate::ctx::ScriptCtx;
use crate::diagnostics::{FaultObserverGuard, ScriptFault, install_fault_observer};
use crate::field_access::CaptureScriptFields;
use crate::invoke::{FrameTiming, invoke_instance};
use crate::mask::Callback;
use crate::parallel::{DeclaredNodeSlot, declared_script_nodes};
use crate::registry::records::CallbackStatus;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::runners::{
    NativeStageReport, column_instances, run_native_fixed_update, run_native_late_update, run_native_update,
};
use crate::schedule::{native_script_fixed_update_key, native_script_late_update_key, native_script_update_key};
use crate::storage::register_script_components;
use crate::teardown::run_native_despawn_teardown;
use crate::transitions::settle_subtree;

/// Every `#[script]` linked into this binary.
fn linked_scripts() -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    registry
        .register_linked(None)
        .unwrap_or_else(|error| panic!("the linked scripts do not register: {error}"));
    registry
}

/// The harness's script registry. It lives in the world so the despawn and
/// activity observers resolve scripts through the allowlist
/// [`ScriptHarness::insert_resource`] last widened.
struct HarnessScripts(Arc<NativeScriptRegistry>);

impl Resource for HarnessScripts {}

/// A world that attaches Rust scripts and drives their callbacks for a test.
///
/// Its clock starts at zero and advances by the world's [`Time`]:
/// `delta_secs` per [`update`](Self::update), `fixed_delta_time` per
/// [`fixed_update`](Self::fixed_update), both
/// [`DEFAULT_FIXED_DELTA_SECS`] until a test writes them. Every method that
/// runs script code panics after its pass when a script callback faulted,
/// naming the script, the callback and the node.
pub struct ScriptHarness {
    world: World,
    phases: Phases,
    faults: Arc<Mutex<Vec<String>>>,
    _fault_observer: FaultObserverGuard,
}

impl ScriptHarness {
    /// A world with every `#[script]` linked into this binary registered.
    pub fn new() -> Self {
        Self::from_registry(linked_scripts())
    }

    /// The world `app`'s plugins built, as a game's plugins build its world,
    /// with every `#[script]` linked into this binary registered. A test adds
    /// the plugins of the packages its scripts use, so their component
    /// columns and node registrations exist, and a script's required
    /// components are added as a game adds them. The harness wires the script
    /// host itself; `app` holds no script host plugin. `app`'s schedule does
    /// not run: only the harness's passes do.
    pub fn from_app(app: App) -> Self {
        Self::from_world(app.world, linked_scripts())
    }

    /// A world running the scripts `registry` holds, wired as boot wires a
    /// player.
    pub(crate) fn from_registry(registry: NativeScriptRegistry) -> Self {
        Self::from_world(World::new(), registry)
    }

    /// `world` running the scripts `registry` holds, wired as boot wires a
    /// player: the hierarchy, the script columns, the staged-fields column,
    /// the frame clock, the teardown and activity observers, and a fault
    /// observer.
    fn from_world(mut world: World, mut registry: NativeScriptRegistry) -> Self {
        world.register_component::<Parent>(Parent::name());
        world.register_component::<Children>(Children::name());
        register_script_components(&mut world, &mut registry)
            .unwrap_or_else(|error| panic!("the script columns do not register: {error}"));
        PendingScriptFields::register(&mut world);
        let mut resources = ResourceAccessRegistry::new();
        resources.register::<Time>();
        registry.set_resource_access(resources);
        world.insert_resource(HarnessScripts(Arc::new(registry)));
        let mut time = Time::new();
        {
            let state = TimeState::of_mut(&mut time);
            state.set_delta_secs(DEFAULT_FIXED_DELTA_SECS);
            state.set_unscaled_delta_secs(DEFAULT_FIXED_DELTA_SECS);
            state.set_fixed_delta_secs(DEFAULT_FIXED_DELTA_SECS);
        }
        world.insert_resource(time);
        world.register_despawn_observer(|world, node| {
            let registry = scripts(world);
            run_native_despawn_teardown(world, &registry, node);
        });
        script_commands::register_activity_observer(&mut world, |world, root| {
            let registry = scripts(world);
            settle_subtree(world, &registry, root);
        });
        let faults = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&faults);
        let fault_observer = install_fault_observer(
            &mut world,
            Arc::new(move |fault: ScriptFault<'_>| {
                log.lock().push(format!(
                    "`{}` faulted in {} on {:?}",
                    fault.script_name, fault.callback, fault.entity
                ));
            }),
        );
        Self {
            world,
            phases: Phases::new(),
            faults,
            _fault_observer: fault_observer,
        }
    }

    /// A new node.
    pub fn spawn(&mut self) -> Entity {
        self.world.spawn()
    }

    /// Add `component` to `node`, registering its type under its name, as the
    /// editor adds a component it authors. A declared script names it in
    /// `read` or `write` only when it is first added before the first frame
    /// pass after that script's attach. Only the editor-only `authoring`
    /// feature compiles it.
    ///
    /// # Panics
    ///
    /// When `C` is a script: [`attach`](Self::attach) one instead.
    #[cfg(feature = "authoring")]
    pub fn add_component<C: Component>(&mut self, node: Entity, component: C) {
        let name = C::name();
        assert!(
            !scripts(&self.world).contains(ScriptTypeId::from_name(name)),
            "`{name}` is a script: attach it instead"
        );
        self.world.register_component::<C>(name);
        self.world.add_component(node, component);
    }

    /// Insert `resource` and expose it to scripts under its name, as the
    /// host's allowlist exposes an engine resource. A declared script names
    /// it in `resource_read` or `resource_write` only when it is inserted
    /// before the first frame pass after that script's attach.
    pub fn insert_resource<R: Resource>(&mut self, resource: R) {
        let mut harness_scripts = self.world.resource_mut::<HarnessScripts>();
        let registry =
            Arc::get_mut(&mut harness_scripts.0).expect("no pass holds the script registry between harness calls");
        let mut resources = ResourceAccessRegistry::clone(registry.resource_access());
        resources.register::<R>();
        registry.set_resource_access(resources);
        self.world.insert_resource(resource);
    }

    /// Give the world a queue for `E` and expose it to scripts under its
    /// name, as the host's allowlist exposes an engine event.
    pub(crate) fn expose_event<E: Event>(&mut self) {
        let mut harness_scripts = self.world.resource_mut::<HarnessScripts>();
        let registry =
            Arc::get_mut(&mut harness_scripts.0).expect("no pass holds the script registry between harness calls");
        let mut events = EventAccessRegistry::clone(registry.event_access());
        events.register::<E>();
        registry.set_event_access(events);
        self.world.register_event::<E>();
    }

    /// Make the events sent since the last swap the batch scripts read, as
    /// the engine does at the top of a frame.
    pub(crate) fn swap_events(&mut self) {
        self.world.swap_events();
    }

    /// Run `system`, an exclusive system of a package, over the world as the
    /// engine's schedule runs it. Bound callbacks reach the harness's scripts
    /// for its duration.
    pub(crate) fn run_system<R>(&mut self, system: impl FnOnce(&mut World) -> R) -> R {
        let registry = scripts(&self.world);
        install_bound_callback_host(&mut self.world, registry);
        let result = system(&mut self.world);
        remove_bound_callback_host(&mut self.world);
        self.raise_faults();
        result
    }

    /// Attach `script` to `node` the way an authored node attaches it: its
    /// `#[field]` values are staged as the node's authored fields, then the
    /// attach pass meets its requirements, builds the instance from those
    /// fields and fires `Awake` and `OnEnable`. State outside its `#[field]`s
    /// starts from `Default`, as it does for an authored node.
    ///
    /// # Panics
    ///
    /// When `T` is not a script linked into this binary, or the attach fails.
    pub fn attach<T: Component + CaptureScriptFields>(&mut self, node: Entity, script: T) {
        let name = T::name();
        assert!(
            scripts(&self.world).contains(ScriptTypeId::from_name(name)),
            "`{name}` is not a script linked into this binary"
        );
        let fields: Table = script.acacia_capture_fields().into_iter().collect();
        let bytes =
            encode_table(&fields).unwrap_or_else(|error| panic!("the fields of `{name}` do not encode: {error}"));
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields_with_enabled(name.into(), bytes, true);
        self.world.add_component(node, pending);
        let registry = scripts(&self.world);
        let report = attach_pending_native_scripts(&mut self.world, &registry);
        drop(registry);
        assert!(
            report.failures.is_empty(),
            "`{name}` did not attach: {:?}",
            report.failures
        );
        self.raise_faults();
    }

    /// Set the frame delta used by subsequent [`update`](Self::update) calls.
    pub fn set_delta_time(&mut self, delta_time: f32) {
        let mut time = self.world.resource_mut::<Time>();
        let state = TimeState::of_mut(&mut time);
        state.set_delta_secs(delta_time);
    }

    /// Set the unscaled frame delta used by subsequent [`update`](Self::update) calls.
    pub fn set_unscaled_delta_time(&mut self, unscaled_delta_time: f32) {
        let mut time = self.world.resource_mut::<Time>();
        let state = TimeState::of_mut(&mut time);
        state.set_unscaled_delta_secs(unscaled_delta_time);
    }

    /// Set the fixed timestep used by subsequent [`fixed_update`](Self::fixed_update) calls.
    pub fn set_fixed_delta_time(&mut self, fixed_delta_time: f32) {
        let mut time = self.world.resource_mut::<Time>();
        let state = TimeState::of_mut(&mut time);
        state.set_fixed_delta_secs(fixed_delta_time);
    }

    /// Advance the frame clock by `delta_secs`, then run the update pass:
    /// enable transitions, `Start` for instances that have not started, and
    /// `Update`.
    pub fn update(&mut self) {
        let mut time = self.world.resource_mut::<Time>();
        let frame_count = time.frame_count() + 1;
        let elapsed = time.total_secs() + f64::from(time.delta_secs());
        let unscaled_elapsed = time.unscaled_total_secs() + f64::from(time.unscaled_delta_secs());
        let state = TimeState::of_mut(&mut time);
        state.set_frame_count(frame_count);
        state.set_total_secs(elapsed);
        state.set_unscaled_total_secs(unscaled_elapsed);
        self.run_phase(Phase::Update);
    }

    /// Advance the fixed clock by `fixed_delta_time`, then run `FixedUpdate`
    /// on started instances.
    pub fn fixed_update(&mut self) {
        let mut time = self.world.resource_mut::<Time>();
        let fixed_delta = time.fixed_delta_time();
        TimeState::of_mut(&mut time).advance_fixed_tick(fixed_delta, None);
        self.run_phase(Phase::FixedUpdate);
    }

    /// Run `LateUpdate` on started instances.
    pub fn late_update(&mut self) {
        self.run_phase(Phase::LateUpdate);
    }

    /// Run `OnApplicationQuit` on started instances.
    pub fn on_application_quit(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnApplicationQuit));
    }

    /// Run `OnApplicationFocusGained` on started instances.
    pub fn on_application_focus_gained(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnApplicationFocusGained));
    }

    /// Run `OnApplicationFocusLost` on started instances.
    pub fn on_application_focus_lost(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnApplicationFocusLost));
    }

    /// Run `OnApplicationSuspended` on started instances.
    pub fn on_application_suspended(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnApplicationSuspended));
    }

    /// Run `OnApplicationResumed` on started instances.
    pub fn on_application_resumed(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnApplicationResumed));
    }

    /// Run `OnLowMemory` on started instances.
    pub fn on_low_memory(&mut self) {
        self.run(|world, registry| run_native_application_signal(world, registry, Callback::OnLowMemory));
    }

    /// Destroy `node` and its descendants: `OnDisable` and `OnDestroy` run on
    /// their scripts before the nodes go.
    pub fn destroy(&mut self, node: Entity) {
        self.world.despawn_recursive(node);
        self.raise_faults();
    }

    /// Run `f` with the context a callback on `node` gets, then apply the
    /// commands it queued, as a callback's flush applies them.
    ///
    /// Reads and writes components and resources by the names a script
    /// uses, and calls game code that takes a [`ScriptCtx`]. The context
    /// belongs to no script instance, so
    /// [`set_script_enabled`](ScriptCtx::set_script_enabled) needs
    /// [`script`](Self::script) instead.
    pub fn ctx<R>(&mut self, node: Entity, f: impl FnOnce(&mut ScriptCtx<'_>) -> R) -> R {
        let registry = scripts(&self.world);
        let seams = registry.seams();
        let timing = FrameTiming::read(&self.world);
        let mut scope = script_commands::DeferredWorldScope::enter(&mut self.world);
        let result = {
            let world = WorldAccess::from_shared(&*scope.world());
            let mut cx = ScriptCtx::new(
                node,
                timing.delta_time,
                timing.fixed_delta_time,
                timing.elapsed,
                world,
                &seams,
            )
            .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed);
            f(&mut cx)
        };
        scope.commit();
        script_commands::flush_core_commands(&mut self.world);
        drop(registry);
        self.raise_faults();
        result
    }

    /// Run `f` on `node`'s `T` instance with the context its callbacks get,
    /// then apply what it queued and toggled, as a callback's flush does.
    /// For a script's state and for its methods other than callbacks.
    ///
    /// # Panics
    ///
    /// When `T` is not a script linked into this binary, or `node` has none.
    pub fn script<T: Component, R>(&mut self, node: Entity, f: impl FnOnce(&mut T, &mut ScriptCtx<'_>) -> R) -> R {
        let name = T::name();
        let registry = scripts(&self.world);
        let cid = registry
            .get(ScriptTypeId::from_name(name))
            .and_then(|entry| entry.component_type_id())
            .unwrap_or_else(|| panic!("`{name}` is not a script linked into this binary"));
        let seams = registry.seams();
        let timing = FrameTiming::read(&self.world);
        let mut result = None;
        let mut scope = script_commands::DeferredWorldScope::enter(&mut self.world);
        invoke_instance(
            scope.world(),
            &seams,
            node,
            cid,
            timing,
            name,
            "ScriptHarness::script",
            |instance, cx| {
                let script = instance
                    .downcast_mut::<T>()
                    .expect("a script column holds its own type");
                result = Some(f(script, cx));
                CallbackStatus::OK
            },
        );
        scope.commit();
        script_commands::flush_core_commands(&mut self.world);
        drop(registry);
        self.raise_faults();
        result.unwrap_or_else(|| panic!("{node:?} has no `{name}`"))
    }

    /// Run one frame phase as the engine's executor runs it, then raise its
    /// faults.
    fn run_phase(&mut self, phase: Phase) {
        self.declare_attached();
        let executor = self.phases.executor(phase);
        executor.initialize(&mut self.world);
        executor.run(&mut self.world);
        self.raise_faults();
    }

    /// Resolve the declared access of every declared script type attached
    /// since the last frame pass, as boot resolves it before the first frame,
    /// and install the schedule nodes it runs as, as boot installs them.
    fn declare_attached(&mut self) {
        let attached: Vec<ScriptTypeId> = scripts(&self.world)
            .iter()
            .filter(|entry| !entry.is_exclusive() && entry.resolved_access().is_none())
            .filter(|entry| {
                entry
                    .component_type_id()
                    .is_some_and(|cid| !column_instances(&self.world, cid).is_empty())
            })
            .map(|entry| entry.type_id())
            .collect();
        if attached.is_empty() {
            return;
        }
        let HarnessScripts(mut registry) = self
            .world
            .remove_resource::<HarnessScripts>()
            .expect("the harness world holds its script registry");
        let picked = |entry: &ScriptTypeEntry| attached.contains(&entry.type_id());
        let scripts = Arc::get_mut(&mut registry).expect("no pass holds the script registry between harness calls");
        resolve_script_access_of(&self.world, scripts, picked).unwrap_or_else(|error| {
            panic!(
                "the declared access does not resolve: {error}; add the components and insert the resources a \
                 declared script names before the first frame pass after its attach"
            )
        });
        for DeclaredNodeSlot { phase, key, set, node } in declared_script_nodes(&registry, picked) {
            self.phases
                .executor(phase)
                .upsert_system(key, set, ExecutionPlacement::AnyWorker, node);
        }
        self.world.insert_resource(HarnessScripts(registry));
    }

    /// Run one host pass with the current registry, then raise its faults.
    fn run(&mut self, pass: impl FnOnce(&mut World, &NativeScriptRegistry) -> NativeStageReport) {
        let registry = scripts(&self.world);
        pass(&mut self.world, &registry);
        drop(registry);
        self.raise_faults();
    }

    /// Panic with every fault recorded since the last call.
    fn raise_faults(&self) {
        let faults = core::mem::take(&mut *self.faults.lock());
        assert!(faults.is_empty(), "a script callback faulted: {}", faults.join("; "));
    }
}

impl Default for ScriptHarness {
    fn default() -> Self {
        Self::new()
    }
}

/// The harness registry, shared for one pass.
fn scripts(world: &World) -> Arc<NativeScriptRegistry> {
    Arc::clone(&world.resource::<HarnessScripts>().0)
}

/// Run an exclusive stage runner with the current registry.
fn run_stage(world: &mut World, runner: fn(&mut World, &NativeScriptRegistry) -> NativeStageReport) {
    let registry = scripts(world);
    runner(world, &registry);
}

/// The three frame phases scripts run in, each holding what boot installs
/// in it: the exclusive stage runner and the declared script nodes.
struct Phases {
    update: PhaseExecutor,
    fixed_update: PhaseExecutor,
    late_update: PhaseExecutor,
}

impl Phases {
    fn new() -> Self {
        let mut phases = Self {
            update: PhaseExecutor::new(),
            fixed_update: PhaseExecutor::new(),
            late_update: PhaseExecutor::new(),
        };
        phases
            .update
            .upsert_exclusive_system(native_script_update_key(), NATIVE_SCRIPTS_UPDATE_SET, |world| {
                run_stage(world, run_native_update);
            });
        phases.fixed_update.upsert_exclusive_system(
            native_script_fixed_update_key(),
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            |world| run_stage(world, run_native_fixed_update),
        );
        phases.late_update.upsert_exclusive_system(
            native_script_late_update_key(),
            NATIVE_SCRIPTS_LATE_UPDATE_SET,
            |world| run_stage(world, run_native_late_update),
        );
        phases
    }

    fn executor(&mut self, phase: Phase) -> &mut PhaseExecutor {
        match phase {
            Phase::Update => &mut self.update,
            Phase::FixedUpdate => &mut self.fixed_update,
            Phase::LateUpdate => &mut self.late_update,
            other => unreachable!("no script runs in the {other:?} phase"),
        }
    }
}

#[cfg(test)]
#[path = "tests/test_harness/mod.rs"]
mod tests;
