//! `AgentBrain`: a Rust script's self-ticking behavior brain. It drives an
//! execution the host keeps, through the world's `BehaviorSeam`, as the
//! managed `AgentBrain` drives one through the C ABI.

mod asset;
mod binding;
mod drive;
mod error;
mod events;
mod execution;
mod leaves;
mod target;
mod task;
mod value;

#[cfg(all(test, feature = "graph-authoring"))]
#[path = "../tests/brain/mod.rs"]
mod tests;

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::panic::resume_unwind;
use std::sync::Arc;

use acacia_app::Time;
use acacia_core::{AssetRef, Entity};
use acacia_script_host::callbacks::{FixedUpdate, OnDestroy, OnDisable, OnEnable, Update};
use acacia_script_host::ctx::ScriptCtx;

pub use error::{AgentBrainError, BehaviorContractError};
pub use events::{
    FeedbackEventArgs, FeedbackKind, FeedbackResult, GraphChangedEventArgs, StateChangedEventArgs, TaskExitEventArgs,
};
pub use leaves::{LeafProvider, LeafTable};
pub use target::TaskTarget;
pub use task::{BehaviorTask, BehaviorTaskContext, BehaviorTaskRegistry, BehaviorTaskType, DeclaredBehaviorTask};
pub use value::{BehaviorTaskValue, choice_field, read_choice};

use self::asset::load_graph;
use self::binding::BoundGraph;
use self::drive::root_state_name;
use self::execution::Execution;
use crate::blackboard::Blackboard;
use crate::engine::{InstanceState, Operation};
use crate::graph::StateId;
use crate::typed_task::TaskActivations;
use crate::{
    BehaviorClock, BehaviorGraph, BehaviorOutcome, ExecutionId, ExecutionPhase, ExitCause, LayerStatus, PausePolicy,
};

type Handler<L, A> = fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>, &A);

/// A behavior brain a Rust script holds and forwards its lifecycle to.
///
/// The brain runs the graph asset it is given, answering the graph's leaves
/// with the ones `L` declares under `#[behavior_leaves]`. A leaf is a function
/// of the brain, whose [`leaves`](Self::leaves) hold the state it works on, and
/// of the owner's script context. The owning script forwards [`Update`], [`FixedUpdate`],
/// [`OnEnable`], [`OnDisable`] and [`OnDestroy`] to the brain, which advances
/// on the one clock it owns (frame by default). A declared-access owner
/// declares `resource_read(Time)`, for the frame and fixed-step counters the
/// brain reads, and in `write` every component the engine tasks of its graph
/// write; a graph that writes another is refused.
///
/// The first advance, or [`ensure_initialized`](Self::ensure_initialized),
/// loads the assigned graph, binds its leaves and builds the execution. A
/// graph is replaced with [`set_graph`](Self::set_graph), which checks the
/// candidate at once and swaps it in at the next advance, so a leaf may ask
/// for it. Disabling the owner stops the execution, enabling it starts a new
/// one, and destroying it ends it.
///
/// A clone starts without an execution: it keeps the graph, the clock, the
/// handlers and `L`, as a node copied in the editor does.
pub struct AgentBrain<L> {
    leaves: L,
    graph: AssetRef<BehaviorGraph>,
    clock: BehaviorClock,
    tick_interval: u32,
    pause_policy: PausePolicy,
    scratch: Blackboard,
    handlers: Handlers<L>,
    runner: Option<Runner<L>>,
    pending_swap: Option<PendingSwap<L>>,
    stopped_by_disable: bool,
    dispatch: Dispatch,
    /// What `bind_target` bound, for this execution and the ones after it.
    targets: BTreeMap<NonZeroU32, Entity>,
}

struct Handlers<L> {
    state_changed: Vec<Handler<L, StateChangedEventArgs>>,
    graph_changed: Vec<Handler<L, GraphChangedEventArgs>>,
    task_exit: Vec<Handler<L, TaskExitEventArgs>>,
    feedback: Vec<Handler<L, FeedbackEventArgs>>,
}

impl<L> Clone for Handlers<L> {
    fn clone(&self) -> Self {
        Self {
            state_changed: self.state_changed.clone(),
            graph_changed: self.graph_changed.clone(),
            task_exit: self.task_exit.clone(),
            feedback: self.feedback.clone(),
        }
    }
}

impl<L> Default for Handlers<L> {
    fn default() -> Self {
        Self {
            state_changed: Vec::new(),
            graph_changed: Vec::new(),
            task_exit: Vec::new(),
            feedback: Vec::new(),
        }
    }
}

struct Runner<L> {
    execution: Execution,
    active: BoundGraph<L>,
    revision: u64,
    /// The graph a swap in progress activates once the VM moves to its revision.
    candidate: Option<BoundGraph<L>>,
    activations: TaskActivations<dyn BehaviorTask>,
}

struct PendingSwap<L> {
    graph: AssetRef<BehaviorGraph>,
    bound: BoundGraph<L>,
    preserve_state: bool,
}

/// What the leaf being answered runs for; cleared when the operation ends.
#[derive(Clone, Copy, Default)]
struct Dispatch {
    driving: bool,
    just_entered: bool,
    execution: Option<ExecutionId>,
    delta_time: f32,
}

impl<L: Default> Default for AgentBrain<L> {
    fn default() -> Self {
        Self {
            leaves: L::default(),
            graph: AssetRef::nil(),
            clock: BehaviorClock::Frame,
            tick_interval: 1,
            pause_policy: PausePolicy::Freeze,
            scratch: Blackboard::default(),
            handlers: Handlers::default(),
            runner: None,
            pending_swap: None,
            stopped_by_disable: false,
            dispatch: Dispatch::default(),
            targets: BTreeMap::new(),
        }
    }
}

impl<L: Clone> Clone for AgentBrain<L> {
    fn clone(&self) -> Self {
        Self {
            leaves: self.leaves.clone(),
            graph: self.graph,
            clock: self.clock,
            tick_interval: self.tick_interval,
            pause_policy: self.pause_policy,
            scratch: Blackboard::default(),
            handlers: self.handlers.clone(),
            runner: None,
            pending_swap: None,
            stopped_by_disable: false,
            dispatch: Dispatch::default(),
            targets: BTreeMap::new(),
        }
    }
}

impl<L: LeafProvider> AgentBrain<L> {
    /// The state the brain's leaves work on.
    pub fn leaves(&self) -> &L {
        &self.leaves
    }

    /// The state the brain's leaves work on, to write.
    pub fn leaves_mut(&mut self) -> &mut L {
        &mut self.leaves
    }

    /// The assigned graph asset.
    pub fn graph(&self) -> AssetRef<BehaviorGraph> {
        self.graph
    }

    /// The graph driving the brain, or `None` before it is initialized.
    pub fn active_asset(&self) -> Option<&BehaviorGraph> {
        self.runner.as_ref().map(|runner| &*runner.active.asset)
    }

    /// The state of the root region, or `None` before the first evaluation or
    /// when the root is a behavior tree.
    pub fn current_state(&self) -> Option<&str> {
        self.root_state(|state| state.current)
    }

    /// The state the root region left last, or `None`.
    pub fn previous_state(&self) -> Option<&str> {
        self.root_state(|state| state.previous)
    }

    /// The root region's latest status, [`LayerStatus::Running`] before the first evaluation.
    pub fn status(&self) -> LayerStatus {
        self.state().map_or(LayerStatus::Running, |state| state.status)
    }

    /// Whether the execution can still advance; [`ExecutionPhase::Active`] before initialization.
    pub fn phase(&self) -> ExecutionPhase {
        self.state().map_or(ExecutionPhase::Active, |state| state.phase)
    }

    /// Whether [`pause`](Self::pause) froze the execution.
    pub fn is_paused(&self) -> bool {
        self.state().is_some_and(|state| state.paused)
    }

    /// The clock that owns the execution.
    pub fn clock(&self) -> BehaviorClock {
        self.clock
    }

    /// How many steps of an automatic clock make one evaluation.
    pub fn tick_interval(&self) -> u32 {
        self.tick_interval
    }

    /// The owner's stable offset within [`tick_interval`](Self::tick_interval),
    /// zero before initialization.
    pub fn tick_phase(&self) -> u32 {
        self.state().map_or(0, |state| state.tick_phase)
    }

    /// What happens to the time that passes while the brain is paused.
    pub fn pause_policy(&self) -> PausePolicy {
        self.pause_policy
    }

    /// How many ticks were refused because another source owns the clock or
    /// the step already advanced.
    pub fn rejected_ticks(&self) -> u32 {
        self.state().map_or(0, |state| state.rejected_ticks)
    }

    /// How many accepted outcomes were dropped because their activation ended first.
    pub fn dropped_feedback(&self) -> u32 {
        self.state().map_or(0, |state| state.dropped_feedback)
    }

    /// Whether the task leaf being answered became active in this evaluation.
    pub fn leaf_just_entered(&self) -> bool {
        self.dispatch.just_entered
    }

    /// The activation the leaf being answered runs for, `None` outside a task leaf.
    pub fn leaf_execution(&self) -> Option<ExecutionId> {
        self.dispatch.execution
    }

    /// The time the evaluation answering a leaf covers, including steps a lower
    /// tick rate skipped; zero outside a leaf.
    pub fn delta_time(&self) -> f32 {
        self.dispatch.delta_time
    }

    /// The brain's blackboard, its graph-private working memory.
    pub fn scratch(&self) -> &Blackboard {
        &self.scratch
    }

    /// The brain's blackboard, to write.
    pub fn scratch_mut(&mut self) -> &mut Blackboard {
        &mut self.scratch
    }

    /// Add `handler` for every state a finite-state region of the graph enters.
    pub fn on_state_changed(&mut self, handler: Handler<L, StateChangedEventArgs>) {
        self.handlers.state_changed.push(handler);
    }

    /// Add `handler` for every graph replacement [`set_graph`](Self::set_graph) completes.
    pub fn on_graph_changed(&mut self, handler: Handler<L, GraphChangedEventArgs>) {
        self.handlers.graph_changed.push(handler);
    }

    /// Add `handler` for the end of every task activation. A panic in it is
    /// raised once the operation has finished, and never stops the teardown.
    pub fn on_task_exit(&mut self, handler: Handler<L, TaskExitEventArgs>) {
        self.handlers.task_exit.push(handler);
    }

    /// Add `handler` for every posted outcome, at the start of the evaluation that delivers it.
    pub fn on_feedback(&mut self, handler: Handler<L, FeedbackEventArgs>) {
        self.handlers.feedback.push(handler);
    }

    /// Load the assigned graph, bind its leaves and build the execution, if
    /// that has not happened yet. The first advance does it; call this to
    /// surface a configuration error early.
    pub fn ensure_initialized(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        if self.runner.is_some() {
            return Ok(());
        }
        let asset = load_graph(cx, self.graph)?;
        let bound = BoundGraph::bind(cx, self.graph, asset)?;
        self.adopt(cx, bound, false)
    }

    /// Replace the graph with `graph`. The candidate is loaded and its leaves
    /// bound at once; a running brain swaps it in at the next advance of its
    /// clock, so a leaf may call this. With `preserve_state`, the new graph
    /// re-enters the root state of the same name.
    pub fn set_graph(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        graph: AssetRef<BehaviorGraph>,
        preserve_state: bool,
    ) -> Result<(), AgentBrainError> {
        let asset = load_graph(cx, graph)?;
        let bound = BoundGraph::bind(cx, graph, asset)?;
        if self.runner.is_none() {
            self.graph = graph;
            return self.adopt(cx, bound, false);
        }
        self.pending_swap = Some(PendingSwap {
            graph,
            bound,
            preserve_state,
        });
        Ok(())
    }

    /// Advance a manually clocked brain by one evaluation, after any pending
    /// graph swap. Any other clock refuses, and the refusal counts in
    /// [`rejected_ticks`](Self::rejected_ticks).
    pub fn tick(&mut self, cx: &mut ScriptCtx<'_>, delta_time: f32) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        if self.clock == BehaviorClock::Manual {
            self.apply_pending_swap(cx)?;
        }
        self.drive(cx, Operation::Tick(delta_time))
    }

    /// Assign the clock that owns the execution, how many of its steps make
    /// one evaluation, and what happens to time while paused. The
    /// configuration survives restarts and graph replacement. A manual clock
    /// evaluates on every tick, so its interval is 1.
    pub fn configure_clock(
        &mut self,
        clock: BehaviorClock,
        tick_interval: u32,
        pause_policy: PausePolicy,
    ) -> Result<(), AgentBrainError> {
        if tick_interval == 0 || (clock == BehaviorClock::Manual && tick_interval != 1) {
            return Err(AgentBrainError::InvalidTickInterval { clock, tick_interval });
        }
        if let Some(runner) = &self.runner {
            runner.execution.configure_clock(clock, tick_interval, pause_policy)?;
        }
        self.clock = clock;
        self.tick_interval = tick_interval;
        self.pause_policy = pause_policy;
        Ok(())
    }

    /// Queue an outcome for `execution`, delivered to its task and to the
    /// [`on_feedback`](Self::on_feedback) handlers at the start of a later
    /// evaluation. Posting never runs the graph, so a leaf may post.
    pub fn post_feedback(&mut self, execution: ExecutionId, kind: FeedbackKind, value: u64) -> FeedbackResult {
        match &self.runner {
            Some(runner) => FeedbackResult::of(runner.execution.post_feedback(
                execution,
                BehaviorOutcome {
                    kind: kind.value(),
                    value,
                },
            )),
            None => FeedbackResult::StaleExecution,
        }
    }

    /// Force the root region to `state`, bypassing its transitions.
    pub fn force_state(&mut self, cx: &mut ScriptCtx<'_>, state: &str) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        let graph = Arc::clone(&self.runner()?.active.asset);
        let region = graph.region(graph.root_region()).name();
        self.drive(cx, Operation::ForceState { region, state })
    }

    /// Force the finite-state region `region` to `state`, bypassing its transitions.
    pub fn force_state_in(&mut self, cx: &mut ScriptCtx<'_>, region: &str, state: &str) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.drive(cx, Operation::ForceState { region, state })
    }

    /// Restart the graph from its initial state with new activations, ending
    /// what runs. A brain its owner's disable stopped restarts when enabled.
    pub fn reset(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        if self.stopped_by_disable {
            return Ok(());
        }
        self.drive(cx, Operation::Reset)
    }

    /// Freeze the execution; every activation stays alive until [`resume`](Self::resume).
    pub fn pause(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.runner()?.execution.set_paused(true)
    }

    /// Continue the execution [`pause`](Self::pause) froze.
    pub fn resume(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.runner()?.execution.set_paused(false)
    }

    /// End every activation and stop the execution until [`reset`](Self::reset)
    /// or a graph replacement.
    pub fn stop(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.stopped_by_disable = false;
        self.drive(cx, Operation::Stop(ExitCause::Cancelled))
    }

    fn require_idle(&self) -> Result<(), AgentBrainError> {
        if self.dispatch.driving {
            Err(AgentBrainError::Dispatching)
        } else {
            Ok(())
        }
    }

    fn state(&self) -> Option<InstanceState> {
        self.runner.as_ref().map(|runner| runner.execution.state())
    }

    fn root_state(&self, state: fn(InstanceState) -> Option<StateId>) -> Option<&str> {
        let runner = self.runner.as_ref()?;
        root_state_name(&runner.active.asset, state(runner.execution.state())?)
    }

    /// Builds a fresh execution of `bound` from its initial state.
    fn adopt(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        mut bound: BoundGraph<L>,
        raise_event: bool,
    ) -> Result<(), AgentBrainError> {
        let execution = Execution::open(cx, &bound.asset, std::mem::take(&mut bound.engine_tasks));
        execution.configure_clock(self.clock, self.tick_interval, self.pause_policy)?;
        for (&target, &entity) in &self.targets {
            execution.bind_target(target, Some(entity));
        }
        let previous_asset = self.runner.take().map(|runner| runner.active.asset);
        let new_asset = Arc::clone(&bound.asset);
        self.runner = Some(Runner {
            revision: execution.state().revision,
            execution,
            active: bound,
            candidate: None,
            activations: TaskActivations::default(),
        });
        if raise_event {
            self.raise_graph_changed(cx, previous_asset, new_asset);
        }
        Ok(())
    }

    fn apply_pending_swap(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        let Some(mut pending) = self.pending_swap.take() else {
            return Ok(());
        };
        let Some(runner) = &mut self.runner else {
            self.graph = pending.graph;
            return self.adopt(cx, pending.bound, true);
        };
        let previous_asset = Arc::clone(&runner.active.asset);
        let new_asset = Arc::clone(&pending.bound.asset);
        let operation = Operation::Swap {
            graph: &new_asset,
            preserve_state: pending.preserve_state,
            tasks: std::mem::take(&mut pending.bound.engine_tasks),
        };
        runner.candidate = Some(pending.bound);
        let result = self.drive(cx, operation);
        let runner = self.runner_mut()?;
        let activated = runner.candidate.take().is_none();
        if activated {
            self.graph = pending.graph;
        }
        result?;
        if !activated {
            return Err(AgentBrainError::runtime(
                "the swap finished without activating the new graph",
            ));
        }
        self.raise_graph_changed(cx, Some(previous_asset), new_asset);
        Ok(())
    }

    fn raise_graph_changed(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        previous_asset: Option<Arc<BehaviorGraph>>,
        new_asset: Arc<BehaviorGraph>,
    ) {
        let args = GraphChangedEventArgs {
            previous_asset,
            new_asset,
        };
        let mut index = 0;
        while let Some(&handler) = self.handlers.graph_changed.get(index) {
            handler(self, cx, &args);
            index += 1;
        }
    }

    /// Advances on `source` when it is the brain's clock.
    fn advance(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        source: BehaviorClock,
        step: u64,
        delta_time: f32,
    ) -> Result<(), AgentBrainError> {
        if self.clock != source {
            return Ok(());
        }
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.apply_pending_swap(cx)?;
        if self.phase() == ExecutionPhase::Stopped {
            return Ok(());
        }
        let operation = Operation::Step {
            clock: source,
            step,
            delta_time,
        };
        self.drive(cx, operation)
    }

    fn fail(result: Result<(), AgentBrainError>) {
        if let Err(error) = result {
            panic!("{}: {error}", std::any::type_name::<Self>());
        }
    }
}

/// The frame and fixed-step counters, or `None` when the owner cannot see `Time`.
fn steps(cx: &ScriptCtx<'_>) -> Option<(u64, u64)> {
    cx.resource::<Time>()
        .map(|time| (time.frame_count(), time.fixed_tick_count()))
}

/// Advances a frame-clocked brain. A failure is raised as a panic, which the
/// script host reports as a fault of the owner's callback.
impl<L: LeafProvider> Update for AgentBrain<L> {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.clock != BehaviorClock::Frame {
            return;
        }
        let step = steps(cx).map_or(0, |(frame, _)| frame);
        let delta_time = cx.delta_time();
        Self::fail(self.advance(cx, BehaviorClock::Frame, step, delta_time));
    }
}

/// Advances a fixed-clocked brain.
impl<L: LeafProvider> FixedUpdate for AgentBrain<L> {
    fn fixed_update(&mut self, cx: &mut ScriptCtx) {
        if self.clock != BehaviorClock::Fixed {
            return;
        }
        let step = steps(cx).map_or(0, |(_, fixed)| fixed);
        let delta_time = cx.fixed_delta_time();
        Self::fail(self.advance(cx, BehaviorClock::Fixed, step, delta_time));
    }
}

/// Starts a new execution when the owner's own disable stopped the last one.
impl<L: LeafProvider> OnEnable for AgentBrain<L> {
    fn on_enable(&mut self, cx: &mut ScriptCtx) {
        if !self.stopped_by_disable {
            return;
        }
        self.stopped_by_disable = false;
        if self.runner.is_some() {
            Self::fail(self.reset(cx));
        }
    }
}

/// Stops the execution, because a disabled owner no longer advances it.
impl<L: LeafProvider> OnDisable for AgentBrain<L> {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        if self.state().is_none_or(|state| state.phase != ExecutionPhase::Active) {
            return;
        }
        self.stopped_by_disable = true;
        Self::fail(self.drive(cx, Operation::Stop(ExitCause::Disabled)));
    }
}

/// Ends the execution and every activation it still holds.
impl<L: LeafProvider> OnDestroy for AgentBrain<L> {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        let Some(state) = self.state() else {
            return;
        };
        let stopped = if state.phase == ExecutionPhase::Active {
            self.drive(cx, Operation::Stop(ExitCause::Cancelled))
        } else {
            Ok(())
        };
        let mut held = None;
        self.exit_activations(cx, ExitCause::Cancelled, &mut held);
        self.pending_swap = None;
        if let Some(runner) = self.runner.take() {
            runner.execution.close(cx, ExitCause::Cancelled);
        }
        if let Some(payload) = held {
            resume_unwind(payload);
        }
        Self::fail(stopped);
    }
}
