use std::collections::VecDeque;
use std::sync::Arc;

use crate::bt::{BtResponse, BtRuntimeNodeId};
use crate::fsm::FsmResponse;
use crate::{
    BehaviorGraph, ExecutionPhase, ExitCause, LayerStatus, RegionBody, RootCompletion, StateId,
};

use super::arena::{RegionCompletion, RegionMachine, RegionRequest, RuntimeArena, RuntimeId};
use super::clock::ClockState;
use super::drive::{Continuation, leaf_index};
use super::history::{History, HistoryEvent};
use super::{LeafResult, TaskExit, VmError, VmFeedback, VmYield};

#[derive(Clone, Debug)]
pub struct BehaviorVm {
    pub(super) graph: Arc<BehaviorGraph>,
    graph_revision: u64,
    pub(super) arena: RuntimeArena,
    status: LayerStatus,
    pub(super) phase: ExecutionPhase,
    pub(super) paused: bool,
    pub(super) next_execution: u64,
    pub(super) clock: ClockState,
    pub(super) feedback: VecDeque<VmFeedback>,
    pub(super) dropped_feedback: u32,
    pub(super) operation: Option<Operation>,
    pub(super) pending: Option<ExternalPending>,
    pub(super) history: History,
    pub(super) forced_conditions: Vec<(u32, bool)>,
}

#[derive(Clone, Debug)]
pub(super) struct Operation {
    pub(super) current: RuntimeId,
    pub(super) continuations: Vec<Continuation>,
    pub(super) top: TopOperation,
}

#[derive(Clone, Debug)]
pub(super) enum TopOperation {
    Feedback {
        delta_time: f32,
        remaining: usize,
    },
    Tick,
    ForceState,
    Reset,
    Stop(ExitCause),
    Finish(LayerStatus),
    Release,
    Swap {
        graph: Arc<BehaviorGraph>,
        preserve_state: Option<String>,
    },
    SwapForce,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ExternalPending {
    FsmCondition(RuntimeId),
    FsmAction(RuntimeId),
    FsmStateChange(RuntimeId),
    BtCondition(RuntimeId),
    BtTask {
        runtime: RuntimeId,
        node: BtRuntimeNodeId,
        leaf: crate::LeafId,
    },
    BtTaskExit {
        runtime: RuntimeId,
        status: LayerStatus,
    },
    BtLeafAbort(RuntimeId),
    Feedback,
}

pub(super) enum TopCompletion {
    Yield(VmYield),
    Continue(RegionRequest),
}

impl BehaviorVm {
    pub fn new(graph: BehaviorGraph) -> Self {
        let graph = Arc::new(graph);
        let arena = RuntimeArena::new(&graph);
        Self {
            graph,
            graph_revision: 1,
            arena,
            status: LayerStatus::Running,
            phase: ExecutionPhase::Active,
            paused: false,
            next_execution: 1,
            clock: ClockState::default(),
            feedback: VecDeque::new(),
            dropped_feedback: 0,
            operation: None,
            pending: None,
            history: History::default(),
            forced_conditions: Vec::new(),
        }
    }

    pub fn graph(&self) -> &BehaviorGraph {
        &self.graph
    }

    pub fn graph_revision(&self) -> u64 {
        self.graph_revision
    }

    pub fn status(&self) -> LayerStatus {
        self.status
    }

    pub fn current_state(&self) -> Option<StateId> {
        self.root_fsm().and_then(|runtime| runtime.current_state())
    }

    pub fn previous_state(&self) -> Option<StateId> {
        self.root_fsm().and_then(|runtime| runtime.previous_state())
    }

    pub(super) fn runtime_arena(&self) -> &RuntimeArena {
        &self.arena
    }

    pub(super) fn begin_root_tick(&mut self, delta_time: f32) -> Result<VmYield, VmError> {
        let root = self.arena.root();
        let request = self.arena.begin_tick(root, delta_time)?;
        self.operation = Some(Operation {
            current: root,
            continuations: Vec::new(),
            top: TopOperation::Tick,
        });
        self.drive(request)
    }

    pub fn begin_reset(&mut self) -> Result<VmYield, VmError> {
        self.require_idle()?;
        let root = self.arena.root();
        let request = self.arena.begin_reset(root)?;
        self.operation = Some(Operation {
            current: root,
            continuations: Vec::new(),
            top: TopOperation::Reset,
        });
        self.drive(request)
    }

    pub fn begin_force_state(&mut self, region: &str, state: &str) -> Result<VmYield, VmError> {
        self.require_idle()?;
        if self.phase != ExecutionPhase::Active {
            return Err(VmError::NotActive);
        }
        let region_id = self
            .graph
            .region_id(region)
            .ok_or_else(|| VmError::UnknownRegion(region.to_owned()))?;
        let RegionBody::Fsm(definition) = self.graph.region(region_id).body() else {
            return Err(VmError::RegionNotFsm(region.to_owned()));
        };
        let state_id = definition
            .state_id(state)
            .ok_or_else(|| VmError::UnknownState {
                region: region.to_owned(),
                state: state.to_owned(),
            })?;
        let runtime = match self.arena.active_runtimes(region_id).as_slice() {
            [] => return Err(VmError::InactiveRegion(region.to_owned())),
            [runtime] => *runtime,
            _ => return Err(VmError::AmbiguousRegion(region.to_owned())),
        };
        let request = self.arena.begin_force(runtime, state_id)?;
        self.operation = Some(Operation {
            current: runtime,
            continuations: Vec::new(),
            top: TopOperation::ForceState,
        });
        self.drive(request)
    }

    pub fn begin_swap(
        &mut self,
        graph: BehaviorGraph,
        preserve_state: bool,
    ) -> Result<VmYield, VmError> {
        self.require_idle()?;
        let preserve_state = preserve_state
            .then(|| self.root_state_name().map(str::to_owned))
            .flatten();
        self.begin_teardown(TopOperation::Swap {
            graph: Arc::new(graph),
            preserve_state,
        })
    }

    pub(super) fn begin_teardown(&mut self, top: TopOperation) -> Result<VmYield, VmError> {
        let root = self.arena.root();
        let request = self.arena.begin_abort(root)?;
        self.operation = Some(Operation {
            current: root,
            continuations: Vec::new(),
            top,
        });
        self.drive(request)
    }

    pub fn submit(&mut self, result: LeafResult) -> Result<VmYield, VmError> {
        let pending = self.pending.ok_or(VmError::NotWaitingForLeaf)?;
        let request = match (pending, result) {
            (ExternalPending::FsmCondition(runtime), LeafResult::Condition(value)) => self
                .arena
                .resume_fsm(runtime, FsmResponse::Condition(value))?,
            (ExternalPending::FsmAction(runtime), LeafResult::Action) => self
                .arena
                .resume_fsm(runtime, FsmResponse::ActionComplete)?,
            (ExternalPending::BtCondition(runtime), LeafResult::Condition(value)) => self
                .arena
                .resume_bt(runtime, BtResponse::Condition(value))?,
            (
                ExternalPending::BtTask { runtime, node, .. },
                LeafResult::Task(LayerStatus::Running),
            ) => {
                debug_assert!(self.arena.bt_task(runtime, node).is_some());
                self.arena
                    .resume_bt(runtime, BtResponse::Task(LayerStatus::Running))?
            }
            (
                ExternalPending::BtTask {
                    runtime,
                    node,
                    leaf,
                },
                LeafResult::Task(status),
            ) => {
                let execution = self
                    .arena
                    .end_bt_task(runtime, node)
                    .ok_or(VmError::RuntimeInvariant("completed task has no execution"))?;
                self.pending = Some(ExternalPending::BtTaskExit { runtime, status });
                self.record(HistoryEvent::TaskExited {
                    region: self.arena.entry(runtime).region,
                    node: node.index(),
                    leaf,
                    execution,
                    status,
                    cause: ExitCause::Completed,
                });
                return Ok(VmYield::TaskExited(TaskExit {
                    index: leaf_index(leaf)?,
                    execution,
                    status,
                    cause: ExitCause::Completed,
                }));
            }
            (
                ExternalPending::FsmStateChange(_)
                | ExternalPending::BtLeafAbort(_)
                | ExternalPending::BtTaskExit { .. }
                | ExternalPending::Feedback,
                _,
            ) => return Err(VmError::NotWaitingForLeaf),
            _ => return Err(VmError::WrongLeafResultKind),
        };
        self.pending = None;
        self.drive(request)
    }

    pub fn continue_event(&mut self) -> Result<VmYield, VmError> {
        let pending = self.pending.ok_or(VmError::NotWaitingForEvent)?;
        let request = match pending {
            ExternalPending::FsmStateChange(runtime) => self
                .arena
                .resume_fsm(runtime, FsmResponse::StateChangeDelivered)?,
            ExternalPending::BtLeafAbort(runtime) => self
                .arena
                .resume_bt(runtime, BtResponse::LeafAbortDelivered)?,
            ExternalPending::BtTaskExit { runtime, status } => {
                self.arena.resume_bt(runtime, BtResponse::Task(status))?
            }
            ExternalPending::Feedback => return self.continue_feedback(),
            _ => return Err(VmError::NotWaitingForEvent),
        };
        self.pending = None;
        self.drive(request)
    }

    pub(super) fn cancel_suspended(&mut self) -> Result<(), VmError> {
        let operation = self.operation.take().ok_or(VmError::NoOperation)?;
        self.pending = None;
        self.clock.evaluation_delta = 0.0;
        if let TopOperation::Feedback { delta_time, .. } = operation.top {
            // The evaluation never started, so its time and undelivered outcomes wait for the next.
            self.clock.pending_delta += delta_time;
            return Ok(());
        }
        self.arena.cancel(operation.current)?;
        for continuation in operation.continuations.iter().rev() {
            self.arena.cancel(continuation.parent())?;
        }
        Ok(())
    }

    pub(super) fn require_idle(&self) -> Result<(), VmError> {
        if self.operation.is_some() || self.pending.is_some() {
            Err(VmError::Busy)
        } else {
            Ok(())
        }
    }

    pub(super) fn finish_top(
        &mut self,
        completion: RegionCompletion,
    ) -> Result<TopCompletion, VmError> {
        let operation = self
            .operation
            .take()
            .expect("behavior operation disappeared");
        match operation.top {
            TopOperation::Feedback { .. } => Err(VmError::RuntimeInvariant(
                "feedback delivery completed a region operation",
            )),
            TopOperation::Tick => {
                self.clock.evaluation_delta = 0.0;
                let RegionCompletion::Tick(status) = completion else {
                    return Err(VmError::RuntimeInvariant(
                        "root tick completed with the wrong operation",
                    ));
                };
                self.status = status;
                if status != LayerStatus::Running {
                    self.record(HistoryEvent::RootCompleted(status));
                }
                if status != LayerStatus::Running
                    && self.graph.root_completion() == RootCompletion::Finish
                {
                    let root = self.arena.root();
                    let request = self.arena.begin_abort(root)?;
                    self.operation = Some(Operation {
                        current: root,
                        continuations: Vec::new(),
                        top: TopOperation::Finish(status),
                    });
                    return Ok(TopCompletion::Continue(request));
                }
                Ok(TopCompletion::Yield(VmYield::Complete(status)))
            }
            TopOperation::Finish(status) => {
                self.finish_teardown(completion, ExecutionPhase::Finished)?;
                self.record(HistoryEvent::Finished(status));
                Ok(TopCompletion::Yield(VmYield::Complete(status)))
            }
            top @ (TopOperation::Stop(_) | TopOperation::Release) => {
                self.finish_teardown(completion, ExecutionPhase::Stopped)?;
                self.record(HistoryEvent::Stopped(top.exit_cause()));
                Ok(TopCompletion::Yield(VmYield::Complete(self.status)))
            }
            TopOperation::ForceState => {
                if completion != RegionCompletion::ForceState {
                    return Err(VmError::RuntimeInvariant(
                        "forced state change completed with the wrong operation",
                    ));
                }
                Ok(TopCompletion::Yield(VmYield::Complete(self.status)))
            }
            TopOperation::Reset => {
                if completion != RegionCompletion::Reset {
                    return Err(VmError::RuntimeInvariant(
                        "root reset completed with the wrong operation",
                    ));
                }
                self.status = LayerStatus::Running;
                self.phase = ExecutionPhase::Active;
                self.clock.pending_delta = 0.0;
                self.record(HistoryEvent::Reset);
                Ok(TopCompletion::Yield(VmYield::Complete(self.status)))
            }
            TopOperation::Swap {
                graph,
                preserve_state,
            } => {
                if completion != RegionCompletion::Abort {
                    return Err(VmError::RuntimeInvariant(
                        "graph swap teardown completed with the wrong operation",
                    ));
                }
                self.record(HistoryEvent::Replaced);
                self.graph = graph;
                self.graph_revision = self.graph_revision.wrapping_add(1).max(1);
                self.forced_conditions.clear();
                self.arena = RuntimeArena::new(&self.graph);
                self.status = LayerStatus::Running;
                self.phase = ExecutionPhase::Active;
                self.clock.pending_delta = 0.0;
                if let Some(state) = preserve_state
                    && let Some(state_id) = self.root_state_id(&state)
                {
                    let root = self.arena.root();
                    let request = self.arena.begin_force(root, state_id)?;
                    self.operation = Some(Operation {
                        current: root,
                        continuations: Vec::new(),
                        top: TopOperation::SwapForce,
                    });
                    return Ok(TopCompletion::Continue(request));
                }
                Ok(TopCompletion::Yield(VmYield::Complete(self.status)))
            }
            TopOperation::SwapForce => {
                if completion != RegionCompletion::ForceState {
                    return Err(VmError::RuntimeInvariant(
                        "preserved state entry completed with the wrong operation",
                    ));
                }
                Ok(TopCompletion::Yield(VmYield::Complete(self.status)))
            }
        }
    }

    fn finish_teardown(
        &mut self,
        completion: RegionCompletion,
        phase: ExecutionPhase,
    ) -> Result<(), VmError> {
        if completion != RegionCompletion::Abort {
            return Err(VmError::RuntimeInvariant(
                "execution teardown completed with the wrong operation",
            ));
        }
        self.phase = phase;
        Ok(())
    }

    fn root_fsm(&self) -> Option<&crate::fsm::FsmRuntime> {
        match &self.arena.entry(self.arena.root()).machine {
            RegionMachine::Fsm(runtime) => Some(runtime),
            RegionMachine::Bt(_) => None,
        }
    }

    fn root_state_name(&self) -> Option<&str> {
        let state = self.current_state()?;
        let RegionBody::Fsm(definition) = self.graph.region(self.graph.root_region()).body() else {
            return None;
        };
        Some(definition.state(state).name())
    }

    fn root_state_id(&self, state: &str) -> Option<StateId> {
        let RegionBody::Fsm(definition) = self.graph.region(self.graph.root_region()).body() else {
            return None;
        };
        definition.state_id(state)
    }
}

impl TopOperation {
    pub(super) fn is_teardown(&self) -> bool {
        matches!(
            self,
            Self::Reset | Self::Stop(_) | Self::Finish(_) | Self::Release | Self::Swap { .. }
        )
    }

    pub(super) fn exit_cause(&self) -> ExitCause {
        match self {
            Self::Reset => ExitCause::Reset,
            Self::Stop(cause) => *cause,
            Self::Release => ExitCause::OwnerLost,
            Self::Swap { .. } => ExitCause::Replaced,
            Self::Feedback { .. }
            | Self::Tick
            | Self::ForceState
            | Self::Finish(_)
            | Self::SwapForce => ExitCause::Preempted,
        }
    }
}
