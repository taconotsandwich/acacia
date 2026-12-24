//! `AgentBrain`: a Rust script's self-ticking behavior brain, driving the VM
//! directly as the managed `AgentBrain` drives it through the C ABI.

mod asset;
mod error;
mod events;
mod leaves;
mod task;

#[cfg(all(test, feature = "graph-authoring"))]
#[path = "../tests/brain/mod.rs"]
mod tests;

use std::any::Any;
use std::ops::{Deref, DerefMut};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use acacia_app::Time;
use acacia_core::AssetRef;
use acacia_script_host::callbacks::{FixedUpdate, OnDestroy, OnDisable, OnEnable, Update};
use acacia_script_host::ctx::{Assets, ScriptCtx};

pub use error::{AgentBrainError, BehaviorContractError};
pub use events::{
    FeedbackEventArgs, FeedbackKind, FeedbackResult, GraphChangedEventArgs, StateChangedEventArgs, TaskExitEventArgs,
};
pub use leaves::{LeafProvider, LeafTable};
pub use task::{BehaviorTask, BehaviorTaskContext, BehaviorTaskRegistry, BehaviorTaskType};

use self::asset::load_graph;
use self::leaves::Leaf;
use self::task::TaskFactory;
use crate::blackboard::Blackboard;
use crate::graph::{RegionBody, RegionId, StateId};
use crate::typed_task::{BehaviorBindingProblem, BehaviorBindingProblemKind, TaskActivations, TaskConfig};
use crate::{
    BehaviorClock, BehaviorGraph, BehaviorOutcome, BehaviorOwner, BehaviorVm, ExecutionId, ExecutionPhase, ExitCause,
    LayerStatus, LeafKind, LeafRequest, LeafResult, PausePolicy, TaskExit, VmError, VmFeedback, VmStateChange, VmYield,
};

/// A panic a notification raised, held until the operation has finished.
type HeldPanic = Option<Box<dyn Any + Send>>;

type Handler<L, A> = fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>, &A);

/// A behavior brain a Rust script holds and forwards its lifecycle to.
///
/// The brain runs the graph asset it is given, answering the graph's leaves
/// with the ones `L` binds in [`LeafProvider::bind_leaves`]. A leaf is a
/// function of the brain, which derefs to `L`, and of the owner's script
/// context. The owning script forwards [`Update`], [`FixedUpdate`],
/// [`OnEnable`], [`OnDisable`] and [`OnDestroy`] to the brain, which advances
/// on the one clock it owns (frame by default). A declared-access owner
/// declares `resource_read(Time)`: the brain reads the frame and fixed-step
/// counters from it.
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

/// How the brain answers the leaf at one index of its graph.
enum Binding<L> {
    Leaf(Leaf<L>),
    Task(TaskFactory),
}

impl<L> Clone for Binding<L> {
    fn clone(&self) -> Self {
        match self {
            Self::Leaf(leaf) => Self::Leaf(*leaf),
            Self::Task(factory) => Self::Task(Arc::clone(factory)),
        }
    }
}

/// A graph bound to the brain's leaves.
struct BoundGraph<L> {
    asset: Arc<BehaviorGraph>,
    bindings: Vec<Binding<L>>,
}

struct Runner<L> {
    owner: BehaviorOwner,
    vm: BehaviorVm,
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
        }
    }
}

impl<L> Deref for AgentBrain<L> {
    type Target = L;

    fn deref(&self) -> &L {
        &self.leaves
    }
}

impl<L> DerefMut for AgentBrain<L> {
    fn deref_mut(&mut self) -> &mut L {
        &mut self.leaves
    }
}

impl<L: LeafProvider> AgentBrain<L> {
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
        let runner = self.runner.as_ref()?;
        root_state_name(runner.vm.graph(), runner.vm.current_state()?)
    }

    /// The state the root region left last, or `None`.
    pub fn previous_state(&self) -> Option<&str> {
        let runner = self.runner.as_ref()?;
        root_state_name(runner.vm.graph(), runner.vm.previous_state()?)
    }

    /// The root region's latest status, [`LayerStatus::Running`] before the first evaluation.
    pub fn status(&self) -> LayerStatus {
        self.runner
            .as_ref()
            .map_or(LayerStatus::Running, |runner| runner.vm.status())
    }

    /// Whether the execution can still advance; [`ExecutionPhase::Active`] before initialization.
    pub fn phase(&self) -> ExecutionPhase {
        self.runner
            .as_ref()
            .map_or(ExecutionPhase::Active, |runner| runner.vm.phase())
    }

    /// Whether [`pause`](Self::pause) froze the execution.
    pub fn is_paused(&self) -> bool {
        self.runner.as_ref().is_some_and(|runner| runner.vm.is_paused())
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
        self.runner.as_ref().map_or(0, |runner| runner.vm.tick_phase())
    }

    /// What happens to the time that passes while the brain is paused.
    pub fn pause_policy(&self) -> PausePolicy {
        self.pause_policy
    }

    /// How many ticks were refused because another source owns the clock or
    /// the step already advanced.
    pub fn rejected_ticks(&self) -> u32 {
        self.runner.as_ref().map_or(0, |runner| runner.vm.rejected_ticks())
    }

    /// How many accepted outcomes were dropped because their activation ended first.
    pub fn dropped_feedback(&self) -> u32 {
        self.runner.as_ref().map_or(0, |runner| runner.vm.dropped_feedback())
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
        let bound = self.bind(cx, self.graph, asset)?;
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
        let bound = self.bind(cx, graph, asset)?;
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
        let first = self.runner_mut()?.vm.begin_tick(delta_time);
        self.drive(cx, first)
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
            return Err(VmError::InvalidTickRate {
                clock,
                tick_interval,
                tick_phase: 0,
            }
            .into());
        }
        if let Some(runner) = &mut self.runner {
            let tick_phase = runner.owner.tick_phase(tick_interval);
            runner
                .vm
                .configure_clock(clock, tick_interval, tick_phase, pause_policy)?;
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
        match &mut self.runner {
            Some(runner) => FeedbackResult::of(runner.vm.post_feedback(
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
        let runner = self.runner_mut()?;
        let graph = runner.vm.graph();
        let root = graph.region(graph.root_region()).name().to_string();
        let first = runner.vm.begin_force_state(&root, state);
        self.drive(cx, first)
    }

    /// Force the finite-state region `region` to `state`, bypassing its transitions.
    pub fn force_state_in(&mut self, cx: &mut ScriptCtx<'_>, region: &str, state: &str) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        let first = self.runner_mut()?.vm.begin_force_state(region, state);
        self.drive(cx, first)
    }

    /// Restart the graph from its initial state with new activations, ending
    /// what runs. A brain its owner's disable stopped restarts when enabled.
    pub fn reset(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        if self.stopped_by_disable {
            return Ok(());
        }
        let first = self.runner_mut()?.vm.begin_reset();
        self.drive(cx, first)
    }

    /// Freeze the execution; every activation stays alive until [`resume`](Self::resume).
    pub fn pause(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        Ok(self.runner_mut()?.vm.pause()?)
    }

    /// Continue the execution [`pause`](Self::pause) froze.
    pub fn resume(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        Ok(self.runner_mut()?.vm.resume()?)
    }

    /// End every activation and stop the execution until [`reset`](Self::reset)
    /// or a graph replacement.
    pub fn stop(&mut self, cx: &mut ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        self.require_idle()?;
        self.ensure_initialized(cx)?;
        self.stopped_by_disable = false;
        let first = self.runner_mut()?.vm.begin_stop(ExitCause::Cancelled);
        self.drive(cx, first)
    }

    fn require_idle(&self) -> Result<(), AgentBrainError> {
        if self.dispatch.driving {
            Err(AgentBrainError::Dispatching)
        } else {
            Ok(())
        }
    }

    fn runner_mut(&mut self) -> Result<&mut Runner<L>, AgentBrainError> {
        self.runner
            .as_mut()
            .ok_or(AgentBrainError::Vm(VmError::RuntimeInvariant(
                "the brain has no execution",
            )))
    }

    /// Binds every leaf `asset` requires, in the graph's leaf order, or names
    /// every one it cannot bind.
    fn bind(
        &self,
        cx: &ScriptCtx<'_>,
        graph: AssetRef<BehaviorGraph>,
        asset: Arc<BehaviorGraph>,
    ) -> Result<BoundGraph<L>, AgentBrainError> {
        let mut table = LeafTable::new();
        L::bind_leaves(&mut table);
        if let Some(name) = table.duplicate() {
            return Err(AgentBrainError::DuplicateLeaf(name.to_string()));
        }
        let mut registry = BehaviorTaskRegistry::default();
        L::register_task_types(&mut registry)?;
        let asset_type = |asset| Assets::get_catalog_type(cx, asset).map_err(|error| error.to_string());
        let mut problems = Vec::new();
        let mut bindings = Vec::with_capacity(asset.required_leaves().len());
        for requirement in asset.required_leaves() {
            let name = requirement.name();
            let binding = match requirement.config() {
                Some(bytes) => {
                    let config = TaskConfig::decode(bytes).ok_or_else(|| AgentBrainError::GraphUnavailable {
                        graph,
                        reason: format!("typed task node '{name}' carries configuration the runtime cannot read"),
                    })?;
                    match registry.get(name) {
                        Some(task_type) => task_type.bind(&config, &asset_type, &mut problems).map(Binding::Task),
                        None => {
                            let message = format!("Task type '{name}' is not registered.");
                            let kind = BehaviorBindingProblemKind::MissingTaskType;
                            problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                            None
                        }
                    }
                }
                None => match table.get(name, requirement.kind()) {
                    Some(leaf) => Some(Binding::Leaf(leaf)),
                    None => {
                        let message = format!(
                            "{:?} '{name}' is not defined; bind a matching leaf in `LeafProvider::bind_leaves`, \
                             or assign a graph that matches this brain.",
                            requirement.kind()
                        );
                        let kind = BehaviorBindingProblemKind::MissingLeaf;
                        problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                        None
                    }
                },
            };
            bindings.extend(binding);
        }
        if problems.is_empty() {
            Ok(BoundGraph { asset, bindings })
        } else {
            Err(BehaviorContractError::new(std::any::type_name::<L>(), asset, problems).into())
        }
    }

    /// Builds a fresh execution of `bound` from its initial state.
    fn adopt(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        bound: BoundGraph<L>,
        raise_event: bool,
    ) -> Result<(), AgentBrainError> {
        let owner = BehaviorOwner::new(cx.entity(), brain_type_id::<L>(), 0);
        let mut vm = BehaviorVm::new((*bound.asset).clone());
        vm.configure_clock(
            self.clock,
            self.tick_interval,
            owner.tick_phase(self.tick_interval),
            self.pause_policy,
        )?;
        let previous_asset = self.runner.take().map(|runner| runner.active.asset);
        let new_asset = Arc::clone(&bound.asset);
        self.runner = Some(Runner {
            owner,
            revision: vm.graph_revision(),
            vm,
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
        let Some(pending) = self.pending_swap.take() else {
            return Ok(());
        };
        let Some(runner) = &mut self.runner else {
            self.graph = pending.graph;
            return self.adopt(cx, pending.bound, true);
        };
        let previous_asset = Arc::clone(&runner.active.asset);
        let new_asset = Arc::clone(&pending.bound.asset);
        let first = runner
            .vm
            .begin_swap((*pending.bound.asset).clone(), pending.preserve_state);
        runner.candidate = Some(pending.bound);
        let result = self.drive(cx, first);
        let runner = self.runner_mut()?;
        let activated = runner.candidate.take().is_none();
        if activated {
            self.graph = pending.graph;
        }
        result?;
        if !activated {
            return Err(VmError::RuntimeInvariant("the swap finished without activating the new graph").into());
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
        let runner = self.runner_mut()?;
        if runner.vm.phase() == ExecutionPhase::Stopped {
            return Ok(());
        }
        let first = runner.vm.begin_step(source, step, delta_time);
        self.drive(cx, first)
    }

    /// Answers every yield of the operation `first` began until it completes.
    /// A failure cancels the suspension, so the VM can take the next
    /// operation; a panic in a notification is raised once the teardown is done.
    fn drive(&mut self, cx: &mut ScriptCtx<'_>, first: Result<VmYield, VmError>) -> Result<(), AgentBrainError> {
        let first = first?;
        let mut held: HeldPanic = None;
        self.dispatch.driving = true;
        let outcome = catch_unwind(AssertUnwindSafe(|| self.drive_to_completion(cx, first, &mut held)));
        self.dispatch = Dispatch::default();
        let result = match outcome {
            Ok(result) => result,
            Err(payload) => {
                self.cancel_suspension();
                resume_unwind(payload)
            }
        };
        if result.is_err() {
            self.cancel_suspension();
        }
        if let Some(payload) = held {
            resume_unwind(payload);
        }
        result
    }

    fn cancel_suspension(&mut self) {
        if let Some(runner) = &mut self.runner {
            // An operation that already finished has nothing to cancel.
            runner.vm.cancel_operation().ok();
        }
    }

    fn drive_to_completion(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        mut next: VmYield,
        held: &mut HeldPanic,
    ) -> Result<(), AgentBrainError> {
        loop {
            self.follow_revision()?;
            next = match next {
                VmYield::Leaf(request) => self.answer_leaf(cx, request, held)?,
                VmYield::StateChanged(change) => {
                    self.deliver_state_changed(cx, change);
                    self.runner_mut()?.vm.continue_event()?
                }
                VmYield::TaskExited(exit) => {
                    self.deliver_task_exit(cx, exit, held);
                    self.runner_mut()?.vm.continue_event()?
                }
                VmYield::Feedback(feedback) => {
                    self.deliver_feedback(cx, feedback);
                    self.runner_mut()?.vm.continue_event()?
                }
                VmYield::Complete(_) => return Ok(()),
            };
        }
    }

    /// Moves to the candidate's bindings once a swap activates its revision.
    fn follow_revision(&mut self) -> Result<(), AgentBrainError> {
        let runner = self.runner_mut()?;
        let revision = runner.vm.graph_revision();
        if revision == runner.revision {
            return Ok(());
        }
        let candidate = runner.candidate.take().ok_or(VmError::RuntimeInvariant(
            "the VM moved to a graph revision the brain did not bind",
        ))?;
        runner.active = candidate;
        runner.revision = revision;
        Ok(())
    }

    fn answer_leaf(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        request: LeafRequest,
        held: &mut HeldPanic,
    ) -> Result<VmYield, AgentBrainError> {
        let runner = self.runner_mut()?;
        let binding = runner
            .active
            .bindings
            .get(request.index as usize)
            .cloned()
            .ok_or(VmError::RuntimeInvariant(
                "the VM asked for a leaf the graph does not have",
            ))?;
        let delta_time = runner.vm.evaluation_delta();
        self.dispatch.execution = request.execution;
        self.dispatch.delta_time = delta_time;
        self.dispatch.just_entered = request.just_entered;
        let result = match (binding, request.kind) {
            (Binding::Leaf(Leaf::Condition(condition)), LeafKind::Condition) => {
                LeafResult::Condition(condition(self, cx))
            }
            (Binding::Leaf(Leaf::Task(task)), LeafKind::Task) => LeafResult::Task(task(self, cx)),
            (Binding::Leaf(Leaf::Action(action)), LeafKind::Action) => {
                if request.exit_action {
                    notify(held, || action(self, cx));
                } else {
                    action(self, cx);
                }
                LeafResult::Action
            }
            (Binding::Task(factory), LeafKind::Task) => {
                let execution = request
                    .execution
                    .ok_or(VmError::RuntimeInvariant("a task leaf has no activation"))?;
                let Self { runner, scratch, .. } = self;
                let runner = runner
                    .as_mut()
                    .ok_or(VmError::RuntimeInvariant("the brain has no execution"))?;
                let mut context = BehaviorTaskContext::new(cx, execution, delta_time, scratch);
                let (task, entered) = runner.activations.activate(execution, || factory());
                if entered {
                    task.enter(&mut context);
                }
                LeafResult::Task(task.tick(&mut context))
            }
            _ => return Err(VmError::RuntimeInvariant("the VM asked for a leaf of another kind").into()),
        };
        self.dispatch.just_entered = false;
        Ok(self.runner_mut()?.vm.submit(result)?)
    }

    fn deliver_state_changed(&mut self, cx: &mut ScriptCtx<'_>, change: VmStateChange) {
        let Some(runner) = &self.runner else {
            return;
        };
        let graph = runner.vm.graph();
        let region = graph.region(change.region);
        let args = StateChangedEventArgs {
            region: region.name().to_string(),
            from_state: change
                .from
                .and_then(|state| state_name(graph, change.region, state))
                .map(str::to_string),
            to_state: state_name(graph, change.region, change.to)
                .unwrap_or_default()
                .to_string(),
            transition_priority: change.priority,
            was_forced: change.forced,
            execution: change.execution,
        };
        let mut index = 0;
        while let Some(&handler) = self.handlers.state_changed.get(index) {
            handler(self, cx, &args);
            index += 1;
        }
    }

    fn deliver_task_exit(&mut self, cx: &mut ScriptCtx<'_>, exit: TaskExit, held: &mut HeldPanic) {
        let Some(runner) = &self.runner else {
            return;
        };
        let task = runner
            .vm
            .graph()
            .required_leaves()
            .get(exit.index as usize)
            .map_or_else(String::new, |leaf| leaf.name().to_string());
        let args = TaskExitEventArgs {
            task,
            execution: exit.execution,
            status: exit.status,
            cause: exit.cause,
            graph_revision: runner.revision,
        };
        notify(held, || {
            let Self { runner, scratch, .. } = self;
            if let Some(runner) = runner
                && let Some(mut task) = runner.activations.remove(exit.execution)
            {
                let mut context = BehaviorTaskContext::new(cx, exit.execution, 0.0, scratch);
                task.exit(&mut context, exit.cause);
            }
        });
        let mut index = 0;
        while let Some(&handler) = self.handlers.task_exit.get(index) {
            notify(held, || handler(self, cx, &args));
            index += 1;
        }
    }

    fn deliver_feedback(&mut self, cx: &mut ScriptCtx<'_>, feedback: VmFeedback) {
        let args = FeedbackEventArgs {
            execution: feedback.execution,
            kind: FeedbackKind::new(feedback.outcome.kind),
            value: feedback.outcome.value,
        };
        let Self { runner, scratch, .. } = self;
        if let Some(task) = runner
            .as_mut()
            .and_then(|runner| runner.activations.get_mut(args.execution))
        {
            let mut context = BehaviorTaskContext::new(cx, args.execution, 0.0, scratch);
            task.feedback(&mut context, args.kind, args.value);
        }
        let mut index = 0;
        while let Some(&handler) = self.handlers.feedback.get(index) {
            handler(self, cx, &args);
            index += 1;
        }
    }

    /// Ends the task activations no exit from the VM will report, latest first.
    fn exit_activations(&mut self, cx: &mut ScriptCtx<'_>, cause: ExitCause, held: &mut HeldPanic) {
        let Self { runner, scratch, .. } = self;
        let Some(runner) = runner else {
            return;
        };
        while let Some((execution, mut task)) = runner.activations.pop() {
            notify(held, || {
                let mut context = BehaviorTaskContext::new(cx, execution, 0.0, scratch);
                task.exit(&mut context, cause);
            });
        }
    }

    fn fail(result: Result<(), AgentBrainError>) {
        if let Err(error) = result {
            panic!("{}: {error}", std::any::type_name::<Self>());
        }
    }
}

/// Runs a notification, holding the first panic it raises until the operation ends.
fn notify(held: &mut HeldPanic, run: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(run)) {
        held.get_or_insert(payload);
    }
}

fn state_name(graph: &BehaviorGraph, region: RegionId, state: StateId) -> Option<&str> {
    match graph.region(region).body() {
        RegionBody::Fsm(fsm) => fsm.states().get(state.value()).map(|state| state.name()),
        RegionBody::BehaviorTree(_) => None,
    }
}

fn root_state_name(graph: &BehaviorGraph, state: StateId) -> Option<&str> {
    state_name(graph, graph.root_region(), state)
}

/// The identity that spreads brains of one leaf type over a tick interval.
fn brain_type_id<L>() -> u64 {
    acacia_core::fnv1a64(std::any::type_name::<L>().as_bytes())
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
        let Some(runner) = &mut self.runner else {
            return;
        };
        if runner.vm.phase() != ExecutionPhase::Active {
            return;
        }
        self.stopped_by_disable = true;
        let first = runner.vm.begin_stop(ExitCause::Disabled);
        Self::fail(self.drive(cx, first));
    }
}

/// Ends the execution and every activation it still holds.
impl<L: LeafProvider> OnDestroy for AgentBrain<L> {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        let Some(runner) = &mut self.runner else {
            return;
        };
        let stopped = if runner.vm.phase() == ExecutionPhase::Active {
            let first = runner.vm.begin_stop(ExitCause::Cancelled);
            self.drive(cx, first)
        } else {
            Ok(())
        };
        let mut held = None;
        self.exit_activations(cx, ExitCause::Cancelled, &mut held);
        self.runner = None;
        self.pending_swap = None;
        if let Some(payload) = held {
            resume_unwind(payload);
        }
        Self::fail(stopped);
    }
}
