//! A brain's hold on its execution, which lives in the host.

use std::num::NonZeroU32;

use acacia_core::Entity;
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::engine::{host_resource, push_world_command, script_attachment, world_access};

use super::error::AgentBrainError;
use crate::ecs::{BehaviorInstanceHandle, BehaviorOwner};
use crate::engine::{
    BehaviorSeam, InstanceState, NativeTaskBindError, NativeTaskBindings, Operation, Progress, TaskCommand, TaskWorld,
};
use crate::typed_task::AssetTypeLookup;
use crate::{BehaviorClock, BehaviorGraph, BehaviorOutcome, ExecutionId, ExitCause, FeedbackRejected, PausePolicy};

/// The seam the world's `BehaviorPlugin` inserted, or that of a world without
/// one.
fn seam(cx: &ScriptCtx<'_>) -> BehaviorSeam {
    host_resource::<BehaviorSeam>(cx).map_or_else(BehaviorSeam::unhosted, |seam| *seam)
}

/// Binds the nodes of `graph` that name an engine task to the task types the
/// world registers.
pub(super) fn bind_engine_tasks(
    cx: &ScriptCtx<'_>,
    graph: &BehaviorGraph,
    asset_type: AssetTypeLookup<'_>,
) -> Result<NativeTaskBindings, NativeTaskBindError> {
    (seam(cx).bind)(world_access(cx), graph, asset_type)
}

/// One execution of a graph: the instance the host opened for the brain, and
/// the functions that reach it. Dropping it leaves an instance the entity's
/// set holds to the end of the script's attachment.
pub(super) struct Execution {
    seam: BehaviorSeam,
    /// `None` only while the execution drops, when the host has it back.
    handle: Option<BehaviorInstanceHandle>,
}

impl Execution {
    /// Opens an execution of `graph` for the script instance `cx` runs. The
    /// entity's set holds it from the flush of the running callback on, as
    /// long as a script attachment is there to end it.
    pub(super) fn open(cx: &ScriptCtx<'_>, graph: &BehaviorGraph, tasks: NativeTaskBindings) -> Self {
        let seam = seam(cx);
        let attachment = script_attachment(cx);
        let (script_type, identity) =
            attachment.map_or((0, 0), |(script_type, identity)| (script_type.value(), identity));
        let handle = (seam.open)(BehaviorOwner::new(cx.entity(), script_type, identity), graph, tasks);
        if attachment.is_some() {
            (seam.hold)(&handle, &pusher(cx));
        }
        Self {
            seam,
            handle: Some(handle),
        }
    }

    fn handle(&self) -> &BehaviorInstanceHandle {
        self.handle
            .as_ref()
            .expect("an execution keeps its handle until it drops")
    }

    /// Runs one operation of the VM and the engine tasks it answers, up to
    /// the yield the brain answers. The instance is free again by then.
    pub(super) fn run(&self, cx: &ScriptCtx<'_>, operation: Operation<'_>) -> Result<Progress, AgentBrainError> {
        let push = pusher(cx);
        (self.seam.run)(self.handle(), &TaskWorld::deferred(world_access(cx), &push), operation)
            .map_err(AgentBrainError::of_vm)
    }

    /// Gives up the operation the VM is suspended in, if any.
    pub(super) fn cancel(&self) {
        (self.seam.cancel)(self.handle());
    }

    pub(super) fn state(&self) -> InstanceState {
        (self.seam.state)(self.handle())
    }

    pub(super) fn configure_clock(
        &self,
        clock: BehaviorClock,
        tick_interval: u32,
        pause_policy: PausePolicy,
    ) -> Result<(), AgentBrainError> {
        (self.seam.configure_clock)(self.handle(), clock, tick_interval, pause_policy).map_err(AgentBrainError::of_vm)
    }

    pub(super) fn set_paused(&self, paused: bool) -> Result<(), AgentBrainError> {
        (self.seam.set_paused)(self.handle(), paused).map_err(AgentBrainError::of_vm)
    }

    pub(super) fn post_feedback(
        &self,
        execution: ExecutionId,
        outcome: BehaviorOutcome,
    ) -> Result<(), FeedbackRejected> {
        (self.seam.post_feedback)(self.handle(), execution, outcome)
    }

    /// Binds `target` to `entity` for the engine tasks, or unbinds it.
    pub(super) fn bind_target(&self, target: NonZeroU32, entity: Option<Entity>) {
        (self.seam.bind_target)(self.handle(), target, entity);
    }

    /// Ends the engine tasks still running and has the entity's set let go.
    pub(super) fn close(self, cx: &ScriptCtx<'_>, cause: ExitCause) {
        let push = pusher(cx);
        (self.seam.end_tasks)(self.handle(), &TaskWorld::deferred(world_access(cx), &push), cause);
        (self.seam.let_go)(self.handle(), &push);
    }
}

impl Drop for Execution {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            (self.seam.release)(handle);
        }
    }
}

/// Queues a world command behind the ones the running callback has queued.
fn pusher<'a>(cx: &'a ScriptCtx<'_>) -> impl Fn(TaskCommand) + 'a {
    move |command| push_world_command(cx, command)
}
