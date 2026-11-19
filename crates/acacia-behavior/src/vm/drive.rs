use crate::bt::{BtRequest, BtResponse, BtRuntimeNodeId};
use crate::fsm::{FsmRequest, FsmResponse};
use crate::{ExitCause, LayerStatus, LeafKind, RegionId};

use super::arena::{RegionCompletion, RegionRequest, RuntimeId};
use super::history::HistoryEvent;
use super::runtime::{BehaviorVm, ExternalPending, TopCompletion};
use super::{ExecutionId, LeafRequest, TaskExit, VmError, VmStateChange, VmYield};

#[derive(Clone, Copy, Debug)]
pub(super) enum Continuation {
    FsmBodyTick {
        parent: RuntimeId,
        child: RuntimeId,
    },
    FsmBodyAbort {
        parent: RuntimeId,
        child: RuntimeId,
    },
    BtRunTick {
        parent: RuntimeId,
        child: RuntimeId,
    },
    BtRunAbort {
        parent: RuntimeId,
        node: BtRuntimeNodeId,
        child: RuntimeId,
    },
}

impl BehaviorVm {
    pub(super) fn drive(&mut self, mut request: RegionRequest) -> Result<VmYield, VmError> {
        loop {
            if let Some(completion) = request.completion() {
                if matches!(
                    completion,
                    RegionCompletion::Abort | RegionCompletion::Reset
                ) {
                    let current = self.current_runtime();
                    self.arena.entry_mut(current).state_execution = None;
                }
                if let Some(continuation) = self
                    .operation
                    .as_mut()
                    .expect("behavior operation disappeared")
                    .continuations
                    .pop()
                {
                    request = self.resume_parent(continuation, completion)?;
                    continue;
                }
                match self.finish_top(completion)? {
                    TopCompletion::Yield(value) => return Ok(value),
                    TopCompletion::Continue(next) => {
                        request = next;
                        continue;
                    }
                }
            }

            let current = self.current_runtime();
            match request {
                RegionRequest::Fsm(FsmRequest::Condition(leaf)) => {
                    if let Some(value) = self.forced_condition(leaf) {
                        request = self
                            .arena
                            .resume_fsm(current, FsmResponse::Condition(value))?;
                        continue;
                    }
                    let execution = self.arena.entry(current).state_execution;
                    self.pending = Some(ExternalPending::FsmCondition(current));
                    return Ok(VmYield::Leaf(LeafRequest {
                        index: leaf_index(leaf)?,
                        kind: LeafKind::Condition,
                        just_entered: false,
                        execution,
                        exit_action: false,
                    }));
                }
                RegionRequest::Fsm(FsmRequest::Action(leaf)) => {
                    return self.yield_fsm_action(current, leaf, false);
                }
                RegionRequest::Fsm(FsmRequest::ExitAction(leaf)) => {
                    return self.yield_fsm_action(current, leaf, true);
                }
                RegionRequest::Fsm(FsmRequest::StateEntered) => {
                    let execution = self.next_execution_id();
                    self.arena.entry_mut(current).state_execution = Some(execution);
                    request = self.arena.resume_fsm(current, FsmResponse::StateEntered)?;
                }
                RegionRequest::Fsm(FsmRequest::CreateBody(region)) => {
                    let child = self.arena.insert_region(&self.graph, region);
                    self.arena.attach_fsm_body(current, child);
                    request = self.arena.resume_fsm(current, FsmResponse::BodyCreated)?;
                }
                RegionRequest::Fsm(FsmRequest::TickBody { region, delta_time }) => {
                    let child = self.require_fsm_body(current, region)?;
                    self.push_continuation(Continuation::FsmBodyTick {
                        parent: current,
                        child,
                    });
                    request = self.arena.begin_tick(child, delta_time)?;
                }
                RegionRequest::Fsm(FsmRequest::AbortBody(region)) => {
                    let child = self.require_fsm_body(current, region)?;
                    self.push_continuation(Continuation::FsmBodyAbort {
                        parent: current,
                        child,
                    });
                    request = self.arena.begin_abort(child)?;
                }
                RegionRequest::Fsm(FsmRequest::DeliverStateChange(change)) => {
                    let execution = self
                        .arena
                        .entry(current)
                        .state_execution
                        .ok_or(VmError::RuntimeInvariant("entered state has no execution"))?;
                    self.pending = Some(ExternalPending::FsmStateChange(current));
                    let change = VmStateChange::new(change, execution);
                    self.record(HistoryEvent::Transition {
                        region: change.region,
                        from: change.from,
                        to: change.to,
                        forced: change.forced,
                        execution,
                    });
                    return Ok(VmYield::StateChanged(change));
                }
                RegionRequest::Bt(BtRequest::Condition { leaf, just_entered }) => {
                    if let Some(value) = self.forced_condition(leaf) {
                        request = self
                            .arena
                            .resume_bt(current, BtResponse::Condition(value))?;
                        continue;
                    }
                    self.pending = Some(ExternalPending::BtCondition(current));
                    return Ok(VmYield::Leaf(LeafRequest {
                        index: leaf_index(leaf)?,
                        kind: LeafKind::Condition,
                        just_entered,
                        execution: None,
                        exit_action: false,
                    }));
                }
                RegionRequest::Bt(BtRequest::Task {
                    node,
                    leaf,
                    just_entered,
                }) => {
                    let existing = self.arena.bt_task(current, node);
                    let execution = match existing {
                        Some(execution) => execution,
                        None => {
                            let execution = self.next_execution_id();
                            self.arena.begin_bt_task(current, node, execution);
                            self.record(HistoryEvent::TaskStarted {
                                region: self.arena.entry(current).region,
                                node: node.index(),
                                leaf,
                                execution,
                            });
                            execution
                        }
                    };
                    self.pending = Some(ExternalPending::BtTask {
                        runtime: current,
                        node,
                        leaf,
                    });
                    return Ok(VmYield::Leaf(LeafRequest {
                        index: leaf_index(leaf)?,
                        kind: LeafKind::Task,
                        just_entered: just_entered || existing.is_none(),
                        execution: Some(execution),
                        exit_action: false,
                    }));
                }
                RegionRequest::Bt(BtRequest::RunCreate { node, region }) => {
                    let child = self.arena.insert_region(&self.graph, region);
                    self.arena.attach_bt_run(current, node, child);
                    request = self.arena.resume_bt(current, BtResponse::RunCreated)?;
                }
                RegionRequest::Bt(BtRequest::RunTick { node, delta_time }) => {
                    let child = self.require_bt_run(current, node)?;
                    self.push_continuation(Continuation::BtRunTick {
                        parent: current,
                        child,
                    });
                    request = self.arena.begin_tick(child, delta_time)?;
                }
                RegionRequest::Bt(BtRequest::RunAbort { node }) => {
                    let child = self.require_bt_run(current, node)?;
                    self.push_continuation(Continuation::BtRunAbort {
                        parent: current,
                        node,
                        child,
                    });
                    request = self.arena.begin_abort(child)?;
                }
                RegionRequest::Bt(BtRequest::LeafAbort { node, leaf }) => {
                    let Some(execution) = self.arena.end_bt_task(current, node) else {
                        request = self
                            .arena
                            .resume_bt(current, BtResponse::LeafAbortDelivered)?;
                        continue;
                    };
                    self.pending = Some(ExternalPending::BtLeafAbort(current));
                    let cause = self.teardown_cause();
                    self.record(HistoryEvent::TaskExited {
                        region: self.arena.entry(current).region,
                        node: node.index(),
                        leaf,
                        execution,
                        status: LayerStatus::Running,
                        cause,
                    });
                    return Ok(VmYield::TaskExited(TaskExit {
                        index: leaf_index(leaf)?,
                        execution,
                        status: LayerStatus::Running,
                        cause,
                    }));
                }
                RegionRequest::Fsm(FsmRequest::Complete(_))
                | RegionRequest::Bt(BtRequest::Complete(_)) => {
                    unreachable!("completion was handled before request dispatch")
                }
            }
        }
    }

    fn yield_fsm_action(
        &mut self,
        runtime: RuntimeId,
        leaf: crate::LeafId,
        exit_action: bool,
    ) -> Result<VmYield, VmError> {
        let execution = self.arena.entry(runtime).state_execution;
        self.pending = Some(ExternalPending::FsmAction(runtime));
        Ok(VmYield::Leaf(LeafRequest {
            index: leaf_index(leaf)?,
            kind: LeafKind::Action,
            just_entered: false,
            execution,
            exit_action,
        }))
    }

    fn current_runtime(&self) -> RuntimeId {
        self.operation
            .as_ref()
            .expect("behavior operation disappeared")
            .current
    }

    fn next_execution_id(&mut self) -> ExecutionId {
        let execution = ExecutionId::from_bits(self.next_execution);
        self.next_execution += 1;
        execution
    }

    fn teardown_cause(&self) -> ExitCause {
        self.operation
            .as_ref()
            .expect("behavior operation disappeared")
            .top
            .exit_cause()
    }

    fn push_continuation(&mut self, continuation: Continuation) {
        let operation = self
            .operation
            .as_mut()
            .expect("behavior operation disappeared");
        operation.current = continuation.child();
        operation.continuations.push(continuation);
    }

    fn require_fsm_body(&self, parent: RuntimeId, region: RegionId) -> Result<RuntimeId, VmError> {
        let child = self
            .arena
            .fsm_body(parent)
            .ok_or(VmError::RuntimeInvariant("FSM body runtime is missing"))?;
        if self.arena.entry(child).region != region {
            return Err(VmError::RuntimeInvariant("FSM body region does not match"));
        }
        Ok(child)
    }

    fn require_bt_run(
        &self,
        parent: RuntimeId,
        node: BtRuntimeNodeId,
    ) -> Result<RuntimeId, VmError> {
        self.arena
            .bt_run(parent, node)
            .ok_or(VmError::RuntimeInvariant("Run node runtime is missing"))
    }

    fn resume_parent(
        &mut self,
        continuation: Continuation,
        completion: RegionCompletion,
    ) -> Result<RegionRequest, VmError> {
        let parent = continuation.parent();
        self.operation
            .as_mut()
            .expect("behavior operation disappeared")
            .current = parent;
        match continuation {
            Continuation::FsmBodyTick { .. } => {
                let RegionCompletion::Tick(status) = completion else {
                    return Err(VmError::RuntimeInvariant(
                        "FSM body tick completed with the wrong operation",
                    ));
                };
                self.arena
                    .resume_fsm(parent, FsmResponse::BodyTicked(status))
            }
            Continuation::FsmBodyAbort { child, .. } => {
                if completion != RegionCompletion::Abort {
                    return Err(VmError::RuntimeInvariant(
                        "FSM body abort completed with the wrong operation",
                    ));
                }
                self.arena.detach_fsm_body(parent, child);
                self.arena.remove(child);
                self.arena.resume_fsm(parent, FsmResponse::BodyAborted)
            }
            Continuation::BtRunTick { .. } => {
                let RegionCompletion::Tick(status) = completion else {
                    return Err(VmError::RuntimeInvariant(
                        "Run node tick completed with the wrong operation",
                    ));
                };
                self.arena.resume_bt(parent, BtResponse::RunStatus(status))
            }
            Continuation::BtRunAbort { node, child, .. } => {
                if completion != RegionCompletion::Abort {
                    return Err(VmError::RuntimeInvariant(
                        "Run node abort completed with the wrong operation",
                    ));
                }
                self.arena.detach_bt_run(parent, node, child);
                self.arena.remove(child);
                self.arena.resume_bt(parent, BtResponse::RunAborted)
            }
        }
    }
}

impl Continuation {
    pub(super) fn parent(self) -> RuntimeId {
        match self {
            Self::FsmBodyTick { parent, .. }
            | Self::FsmBodyAbort { parent, .. }
            | Self::BtRunTick { parent, .. }
            | Self::BtRunAbort { parent, .. } => parent,
        }
    }

    fn child(self) -> RuntimeId {
        match self {
            Self::FsmBodyTick { child, .. }
            | Self::FsmBodyAbort { child, .. }
            | Self::BtRunTick { child, .. }
            | Self::BtRunAbort { child, .. } => child,
        }
    }
}

pub(super) fn leaf_index(leaf: crate::LeafId) -> Result<u32, VmError> {
    u32::try_from(leaf.index())
        .map_err(|_| VmError::RuntimeInvariant("leaf index exceeds the VM wire range"))
}
