//! A world for unit tests of C# scripts.
//!
//! [`ScriptHarness`] steps an app its host built with
//! [`ScriptingPlugin`](crate::ScriptingPlugin) wired into it, with the test
//! process's managed dispatch entry as its dispatcher. The runtime builds it
//! as a game's world, every enabled package installed. A test attaches
//! scripts through `acacia_script_attach` and drives their callbacks one pass
//! at a time. A frame pass runs the engine's
//! managed lifecycle graph for its phase, reconciled into the harness's own
//! phase executors: a declared callback runs as its schedule node with direct
//! world access blocked, and every other callback on the world-exclusive
//! stage runner, as in a game. Before each frame pass the harness reconciles
//! the graph again when the registered scripts or their descriptors changed
//! since the last.
//!
//! The clock starts at zero and moves only when a test runs a pass:
//! [`update`](ScriptHarness::update) advances it by the delta time and
//! [`fixed_update`](ScriptHarness::fixed_update) by the fixed delta time.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_app::engine::TimeState;
use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::system::function_system::System;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, ExecutionPlacement, Phase, PhaseExecutor, ScheduleNodeKey, World};
use acacia_scripting_core::dispatch::{ManagedScriptDispatchPacketFn, ScriptDispatcher};
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::ScriptDispatchControl;

use crate::lifecycle_graph::{
    LifecycleGraphTarget, abort_lifecycle_dispatch, lifecycle_graph_is_stale, reconcile_lifecycle_graph,
};
use crate::systems::{script_active_transitions, script_application_signal};

/// An app that attaches C# scripts and runs their callbacks for a test.
pub(crate) struct ScriptHarness {
    app: App,
    phases: HarnessPhases,
}

impl ScriptHarness {
    /// The harness over `app`, which has the minimal plugins and
    /// [`ScriptingPlugin`](crate::ScriptingPlugin), whose managed callbacks go
    /// to `dispatch_packet`, with every delta time at
    /// [`DEFAULT_FIXED_DELTA_SECS`].
    pub(crate) fn new(mut app: App, dispatch_packet: ManagedScriptDispatchPacketFn) -> Self {
        app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(dispatch_packet);
        let mut time = app.world.resource_mut::<Time>();
        let state = TimeState::of_mut(&mut time);
        state.set_delta_secs(DEFAULT_FIXED_DELTA_SECS);
        state.set_unscaled_delta_secs(DEFAULT_FIXED_DELTA_SECS);
        state.set_fixed_delta_secs(DEFAULT_FIXED_DELTA_SECS);
        let mut harness = Self {
            app,
            phases: HarnessPhases::default(),
        };
        reconcile_lifecycle_graph(&mut harness.app.world, &mut harness.phases);
        harness
    }

    pub(crate) fn world(&mut self) -> &mut World {
        &mut self.app.world
    }

    /// Set the frame delta later [`update`](Self::update) calls advance by.
    pub(crate) fn set_delta_time(&mut self, delta_time: f32) {
        TimeState::of_mut(&mut self.app.world.resource_mut::<Time>()).set_delta_secs(delta_time);
    }

    /// Set the unscaled frame delta later [`update`](Self::update) calls advance by.
    pub(crate) fn set_unscaled_delta_time(&mut self, unscaled_delta_time: f32) {
        TimeState::of_mut(&mut self.app.world.resource_mut::<Time>()).set_unscaled_delta_secs(unscaled_delta_time);
    }

    /// Set the fixed timestep later [`fixed_update`](Self::fixed_update) calls advance by.
    pub(crate) fn set_fixed_delta_time(&mut self, fixed_delta_time: f32) {
        TimeState::of_mut(&mut self.app.world.resource_mut::<Time>()).set_fixed_delta_secs(fixed_delta_time);
    }

    /// Advance the frame clock by the delta time, then run the enable and
    /// disable transitions and the update pass: `Start` for scripts that have
    /// not started, then `Update`.
    pub(crate) fn update(&mut self) {
        let mut time = self.app.world.resource_mut::<Time>();
        let frame_count = time.frame_count() + 1;
        let elapsed = time.elapsed_time() + f64::from(time.delta_time());
        let unscaled_elapsed = time.unscaled_elapsed_time() + f64::from(time.unscaled_delta_time());
        let state = TimeState::of_mut(&mut time);
        state.set_frame_count(frame_count);
        state.set_total_secs(elapsed);
        state.set_unscaled_total_secs(unscaled_elapsed);
        script_active_transitions(&mut self.app.world);
        self.run_phase(Phase::Update);
    }

    /// Advance the fixed clock by the fixed delta time, then run
    /// `FixedUpdate` on started scripts.
    pub(crate) fn fixed_update(&mut self) {
        let mut time = self.app.world.resource_mut::<Time>();
        let fixed_delta_time = time.fixed_delta_time();
        TimeState::of_mut(&mut time).advance_fixed_tick(fixed_delta_time, None);
        self.run_phase(Phase::FixedUpdate);
    }

    /// Run `LateUpdate` on started scripts.
    pub(crate) fn late_update(&mut self) {
        self.run_phase(Phase::LateUpdate);
    }

    /// Run the application callback whose callback mask bit is `mask_bit` on
    /// started scripts. Returns `false`, running nothing, for a bit that
    /// names no application callback.
    pub(crate) fn application_signal(&mut self, mask_bit: u32) -> bool {
        let Some(control) = application_signal_control(mask_bit) else {
            return false;
        };
        script_application_signal(&mut self.app.world, control, mask_bit);
        true
    }

    /// Destroy `node` and its descendants: their scripts run `OnDisable` and
    /// `OnDestroy` before the nodes go. Returns `false` for a dead node.
    pub(crate) fn destroy(&mut self, node: Entity) -> bool {
        if !self.app.world.is_alive(node) {
            return false;
        }
        self.app.world.despawn_recursive(node);
        true
    }

    /// Run one phase's nodes as the engine's executor runs them. A node that
    /// panics leaves the frame's deferred work dropped, as the frame
    /// schedule's panic cleanup drops it, before the panic goes on.
    fn run_phase(&mut self, phase: Phase) {
        let world = &mut self.app.world;
        if lifecycle_graph_is_stale(world) {
            reconcile_lifecycle_graph(world, &mut self.phases);
        }
        let executor = self.phases.executor(phase);
        executor.initialize(world);
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| executor.run(world))) {
            abort_lifecycle_dispatch(world);
            resume_unwind(payload);
        }
    }
}

/// The control that carries the application callback of `mask_bit`.
fn application_signal_control(mask_bit: u32) -> Option<ScriptDispatchControl> {
    Some(match mask_bit {
        CallbackMask::CB_APPLICATION_QUIT => ScriptDispatchControl::ApplicationQuit,
        CallbackMask::CB_APPLICATION_FOCUS_GAINED => ScriptDispatchControl::ApplicationFocusGained,
        CallbackMask::CB_APPLICATION_FOCUS_LOST => ScriptDispatchControl::ApplicationFocusLost,
        CallbackMask::CB_APPLICATION_SUSPENDED => ScriptDispatchControl::ApplicationSuspended,
        CallbackMask::CB_APPLICATION_RESUMED => ScriptDispatchControl::ApplicationResumed,
        CallbackMask::CB_LOW_MEMORY => ScriptDispatchControl::LowMemory,
        _ => return None,
    })
}

/// The three frame phases scripts run in, each holding the lifecycle graph's
/// nodes for its phase.
#[derive(Default)]
struct HarnessPhases {
    update: PhaseExecutor,
    fixed_update: PhaseExecutor,
    late_update: PhaseExecutor,
}

impl HarnessPhases {
    fn executor(&mut self, phase: Phase) -> &mut PhaseExecutor {
        match phase {
            Phase::Update => &mut self.update,
            Phase::FixedUpdate => &mut self.fixed_update,
            Phase::LateUpdate => &mut self.late_update,
            other => unreachable!("the managed lifecycle graph installs no node in the {other:?} phase"),
        }
    }
}

impl LifecycleGraphTarget for HarnessPhases {
    fn upsert_exclusive(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) {
        self.executor(phase).upsert_exclusive_system(key, set, system);
    }

    fn upsert_boxed(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        placement: ExecutionPlacement,
        system: Box<dyn System>,
    ) {
        self.executor(phase).upsert_system(key, set, placement, system);
    }

    fn remove(&mut self, phase: Phase, key: ScheduleNodeKey) {
        self.executor(phase).remove_node(key);
    }

    fn order(&mut self, phase: Phase, before: &str, after: &str) {
        self.executor(phase).configure_set_order(before, after);
    }

    fn clear_order_with_prefix(&mut self, phase: Phase, prefix: &str) {
        self.executor(phase).clear_set_ordering_with_prefix(prefix);
    }
}
