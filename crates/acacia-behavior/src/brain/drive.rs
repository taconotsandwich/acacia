//! Running one operation of a brain to its end: the brain answers each yield
//! of the VM that the host leaves to it.
//!
//! The host's instance is free whenever a leaf, a task or a handler runs, so
//! each may read the brain, post feedback to it or ask it for another graph.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_script_host::ctx::ScriptCtx;

use super::binding::Binding;
use super::error::AgentBrainError;
use super::events::{FeedbackEventArgs, FeedbackKind, StateChangedEventArgs, TaskExitEventArgs};
use super::leaves::{Leaf, LeafProvider};
use super::task::BehaviorTaskContext;
use super::{AgentBrain, Dispatch, Runner};
use crate::engine::{Operation, Progress};
use crate::graph::{RegionBody, RegionId, StateId};
use crate::{
    BehaviorGraph, ExitCause, LeafKind, LeafRequest, LeafResult, TaskExit, VmFeedback, VmStateChange, VmYield,
};

/// A panic a notification raised, held until the operation has finished.
pub(super) type HeldPanic = Option<Box<dyn Any + Send>>;

impl<L: LeafProvider> AgentBrain<L> {
    /// Runs `operation` and answers every yield until it completes. A failure
    /// gives up what is suspended, so the VM can take the next operation; a
    /// panic in a notification is raised once the teardown is done.
    pub(super) fn drive(&mut self, cx: &mut ScriptCtx<'_>, operation: Operation<'_>) -> Result<(), AgentBrainError> {
        self.runner()?.active.require_declared_writes(cx)?;
        let mut held: HeldPanic = None;
        self.dispatch.driving = true;
        let outcome = catch_unwind(AssertUnwindSafe(|| self.drive_to_completion(cx, operation, &mut held)));
        self.dispatch = Dispatch::default();
        if !matches!(outcome, Ok(Ok(()))) {
            self.runner()?.execution.cancel();
        }
        let result = outcome.unwrap_or_else(|payload| resume_unwind(payload));
        if let Some(payload) = held {
            resume_unwind(payload);
        }
        result
    }

    fn drive_to_completion(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        operation: Operation<'_>,
        held: &mut HeldPanic,
    ) -> Result<(), AgentBrainError> {
        let mut progress = self.run(cx, operation)?;
        loop {
            let answer = match progress.next {
                VmYield::Leaf(request) => {
                    Operation::Submit(self.answer_leaf(cx, request, progress.delta_time, held)?)
                }
                VmYield::StateChanged(change) => {
                    self.deliver_state_changed(cx, change);
                    Operation::Continue
                }
                VmYield::TaskExited(exit) => {
                    self.deliver_task_exit(cx, exit, held);
                    Operation::Continue
                }
                VmYield::Feedback(feedback) => {
                    self.deliver_feedback(cx, feedback);
                    Operation::Continue
                }
                VmYield::Complete(_) => return Ok(()),
            };
            progress = self.run(cx, answer)?;
        }
    }

    /// Runs one step in the host, and moves to the candidate's bindings once a
    /// swap activates its revision.
    fn run(&mut self, cx: &ScriptCtx<'_>, operation: Operation<'_>) -> Result<Progress, AgentBrainError> {
        let runner = self.runner_mut()?;
        let progress = runner.execution.run(cx, operation)?;
        if progress.revision != runner.revision {
            runner.active = runner.candidate.take().ok_or_else(|| {
                AgentBrainError::runtime("the runtime moved to a graph revision the brain did not bind")
            })?;
            runner.revision = progress.revision;
        }
        Ok(progress)
    }

    fn answer_leaf(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        request: LeafRequest,
        delta_time: f32,
        held: &mut HeldPanic,
    ) -> Result<LeafResult, AgentBrainError> {
        let binding = self
            .runner()?
            .active
            .bindings
            .get(request.index as usize)
            .cloned()
            .ok_or_else(|| AgentBrainError::runtime("the runtime asked for a leaf the graph does not have"))?;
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
                    .ok_or_else(|| AgentBrainError::runtime("a task leaf has no activation"))?;
                let Self { runner, scratch, .. } = self;
                let runner = runner.as_mut().ok_or_else(no_execution)?;
                let mut context = BehaviorTaskContext::new(cx, execution, delta_time, scratch);
                let (task, entered) = runner.activations.activate(execution, || factory());
                if entered {
                    task.enter(&mut context);
                }
                LeafResult::Task(task.tick(&mut context))
            }
            _ => return Err(AgentBrainError::runtime("the runtime asked for a leaf of another kind")),
        };
        self.dispatch = Dispatch {
            driving: true,
            ..Dispatch::default()
        };
        Ok(result)
    }

    fn deliver_state_changed(&mut self, cx: &mut ScriptCtx<'_>, change: VmStateChange) {
        let Some(runner) = &self.runner else {
            return;
        };
        let graph = &*runner.active.asset;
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
            .active
            .asset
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
    pub(super) fn exit_activations(&mut self, cx: &mut ScriptCtx<'_>, cause: ExitCause, held: &mut HeldPanic) {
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

    pub(super) fn runner(&self) -> Result<&Runner<L>, AgentBrainError> {
        self.runner.as_ref().ok_or_else(no_execution)
    }

    pub(super) fn runner_mut(&mut self) -> Result<&mut Runner<L>, AgentBrainError> {
        self.runner.as_mut().ok_or_else(no_execution)
    }
}

fn no_execution() -> AgentBrainError {
    AgentBrainError::runtime("the brain has no execution")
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

pub(super) fn root_state_name(graph: &BehaviorGraph, state: StateId) -> Option<&str> {
    state_name(graph, graph.root_region(), state)
}
