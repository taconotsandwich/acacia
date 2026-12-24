//! A brain's native tasks while its VM runs: the bindings of the graph it
//! runs, the live activations, their shared state and the bound targets.

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;

use acacia_core::Entity;

use super::set::NativeTaskBindings;
use super::task::{NativeTask, NativeTaskContext, NativeTaskFactory};
use super::world::TaskWorld;
use crate::blackboard::Blackboard;
use crate::typed_task::TaskActivations;
use crate::{BehaviorVm, ExecutionId, ExitCause, LayerStatus, LeafResult, TaskExit, VmError, VmFeedback, VmYield};

pub(crate) struct NativeTaskRuntime {
    bindings: NativeTaskBindings,
    /// The VM graph revision `bindings` belong to.
    revision: u64,
    /// The bindings a swap in progress activates once the VM moves to its revision.
    candidate: Option<NativeTaskBindings>,
    activations: TaskActivations<dyn NativeTask>,
    state: Blackboard,
    targets: BTreeMap<NonZeroU32, Entity>,
}

impl NativeTaskRuntime {
    pub(crate) fn new(vm: &BehaviorVm) -> Self {
        Self {
            bindings: NativeTaskBindings::default(),
            revision: vm.graph_revision(),
            candidate: None,
            activations: TaskActivations::default(),
            state: Blackboard::default(),
            targets: BTreeMap::new(),
        }
    }

    pub(crate) fn bind(&mut self, bindings: NativeTaskBindings) {
        self.bindings = bindings;
    }

    pub(crate) fn stage(&mut self, bindings: NativeTaskBindings) {
        self.candidate = Some(bindings);
    }

    pub(crate) fn bind_target(&mut self, target: NonZeroU32, entity: Entity) {
        self.targets.insert(target, entity);
    }

    pub(crate) fn unbind_target(&mut self, target: NonZeroU32) {
        self.targets.remove(&target);
    }

    /// Answers every native leaf `first` and the yields after it raise, and
    /// returns the first yield the host answers. A native activation's exit
    /// and feedback run here and still reach the host.
    pub(crate) fn drive(
        &mut self,
        vm: &mut BehaviorVm,
        owner: Entity,
        world: &TaskWorld<'_>,
        first: Result<VmYield, VmError>,
    ) -> Result<VmYield, VmError> {
        let mut next = first?;
        loop {
            self.follow_revision(vm)?;
            let request = match next {
                VmYield::Leaf(request) => request,
                VmYield::TaskExited(exit) => {
                    self.exit(owner, world, exit);
                    return Ok(next);
                }
                VmYield::Feedback(feedback) => {
                    self.feedback(owner, world, feedback);
                    return Ok(next);
                }
                VmYield::StateChanged(_) | VmYield::Complete(_) => return Ok(next),
            };
            let Some(factory) = self.bindings.factory(request.index).cloned() else {
                return Ok(next);
            };
            let execution = request
                .execution
                .ok_or(VmError::RuntimeInvariant("a task leaf has no activation"))?;
            let status = self.tick(owner, world, &factory, execution, vm.evaluation_delta());
            next = vm.submit(LeafResult::Task(status))?;
        }
    }

    /// Ends every live activation, latest first, for a brain whose VM will
    /// report no more exits.
    pub(crate) fn end(&mut self, owner: Entity, world: &TaskWorld<'_>, cause: ExitCause) {
        let Self {
            activations,
            state,
            targets,
            ..
        } = self;
        while let Some((execution, mut task)) = activations.pop() {
            let mut context = NativeTaskContext::new(world, owner, execution, 0.0, state, targets);
            task.exit(&mut context, cause);
        }
    }

    /// Ends the activations of `exits` with their causes, and then every
    /// activation they leave, for a brain whose owner is gone.
    pub(crate) fn release(&mut self, owner: Entity, world: &TaskWorld<'_>, exits: &[TaskExit]) {
        for exit in exits {
            self.exit(owner, world, *exit);
        }
        self.end(owner, world, ExitCause::OwnerLost);
    }

    /// Moves to the candidate's bindings once a swap activates its revision.
    fn follow_revision(&mut self, vm: &BehaviorVm) -> Result<(), VmError> {
        let revision = vm.graph_revision();
        if revision == self.revision {
            return Ok(());
        }
        self.bindings = self.candidate.take().ok_or(VmError::RuntimeInvariant(
            "the VM moved to a graph revision whose native tasks were not bound",
        ))?;
        self.revision = revision;
        Ok(())
    }

    fn tick(
        &mut self,
        owner: Entity,
        world: &TaskWorld<'_>,
        factory: &NativeTaskFactory,
        execution: ExecutionId,
        delta_time: f32,
    ) -> LayerStatus {
        let Self {
            activations,
            state,
            targets,
            ..
        } = self;
        let mut context = NativeTaskContext::new(world, owner, execution, delta_time, state, targets);
        let (task, entered) = activations.activate(execution, || factory());
        if entered {
            task.enter(&mut context);
        }
        task.tick(&mut context)
    }

    fn exit(&mut self, owner: Entity, world: &TaskWorld<'_>, exit: TaskExit) {
        if let Some(mut task) = self.activations.remove(exit.execution) {
            let mut context = NativeTaskContext::new(world, owner, exit.execution, 0.0, &mut self.state, &self.targets);
            task.exit(&mut context, exit.cause);
        }
    }

    fn feedback(&mut self, owner: Entity, world: &TaskWorld<'_>, feedback: VmFeedback) {
        let Self {
            activations,
            state,
            targets,
            ..
        } = self;
        if let Some(task) = activations.get_mut(feedback.execution) {
            let mut context = NativeTaskContext::new(world, owner, feedback.execution, 0.0, state, targets);
            task.feedback(&mut context, feedback.outcome);
        }
    }
}

impl fmt::Debug for NativeTaskRuntime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NativeTaskRuntime")
            .field("bindings", &self.bindings)
            .field("revision", &self.revision)
            .field("candidate", &self.candidate)
            .field("activations", &self.activations.executions().collect::<Vec<_>>())
            .field("state", &self.state)
            .field("targets", &self.targets)
            .finish()
    }
}
