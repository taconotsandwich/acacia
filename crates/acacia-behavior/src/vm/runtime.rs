use std::sync::Arc;

use crate::bt::{BtRequest, BtResponse, BtRuntimeNodeId};
use crate::fsm::{FsmRequest, FsmResponse};
use crate::{BehaviorGraph, LayerStatus, LeafKind, RegionBody, RegionId, StateId};

use super::arena::{RegionCompletion, RegionMachine, RegionRequest, RuntimeArena, RuntimeId};
use super::{LeafRequest, LeafResult, VmError, VmStateChange, VmYield};

#[derive(Clone, Debug)]
pub struct BehaviorVm {
    graph: Arc<BehaviorGraph>,
    graph_revision: u64,
    arena: RuntimeArena,
    status: LayerStatus,
    operation: Option<Operation>,
    pending: Option<ExternalPending>,
}

#[derive(Clone, Debug)]
struct Operation {
    current: RuntimeId,
    continuations: Vec<Continuation>,
    top: TopOperation,
}

#[derive(Clone, Debug)]
enum TopOperation {
    Tick,
    ForceState,
    Reset,
    Swap {
        graph: Arc<BehaviorGraph>,
        preserve_state: Option<String>,
    },
    SwapForce,
}

#[derive(Clone, Copy, Debug)]
enum Continuation {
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

#[derive(Clone, Copy, Debug)]
enum ExternalPending {
    FsmCondition(RuntimeId),
    FsmAction(RuntimeId),
    FsmStateChange(RuntimeId),
    BtCondition(RuntimeId),
    BtTask(RuntimeId),
    BtLeafAbort(RuntimeId),
}

enum TopCompletion {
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
            operation: None,
            pending: None,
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

    pub fn begin_tick(&mut self, delta_time: f32) -> Result<VmYield, VmError> {
        self.require_idle()?;
        if !delta_time.is_finite() || delta_time < 0.0 {
            return Err(VmError::InvalidDeltaTime);
        }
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
        let runtime = self
            .arena
            .active_fsm(region_id)
            .ok_or_else(|| VmError::InactiveRegion(region.to_owned()))?;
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
        let root = self.arena.root();
        let request = self.arena.begin_abort(root)?;
        self.operation = Some(Operation {
            current: root,
            continuations: Vec::new(),
            top: TopOperation::Swap {
                graph: Arc::new(graph),
                preserve_state,
            },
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
            (ExternalPending::BtTask(runtime), LeafResult::Task(status)) => {
                self.arena.resume_bt(runtime, BtResponse::Task(status))?
            }
            (ExternalPending::FsmStateChange(_) | ExternalPending::BtLeafAbort(_), _) => {
                return Err(VmError::NotWaitingForLeaf)
            }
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
            _ => return Err(VmError::NotWaitingForEvent),
        };
        self.pending = None;
        self.drive(request)
    }

    pub fn cancel_operation(&mut self) -> Result<(), VmError> {
        let operation = self.operation.take().ok_or(VmError::NoOperation)?;
        self.pending = None;
        self.arena.cancel(operation.current)?;
        for continuation in operation.continuations.iter().rev() {
            self.arena.cancel(continuation.parent())?;
        }
        Ok(())
    }

    fn require_idle(&self) -> Result<(), VmError> {
        if self.operation.is_some() || self.pending.is_some() {
            Err(VmError::Busy)
        } else {
            Ok(())
        }
    }

    fn drive(&mut self, mut request: RegionRequest) -> Result<VmYield, VmError> {
        loop {
            if let Some(completion) = request.completion() {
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

            let current = self
                .operation
                .as_ref()
                .expect("behavior operation disappeared")
                .current;
            match request {
                RegionRequest::Fsm(FsmRequest::Condition(leaf)) => {
                    return self.yield_leaf(
                        ExternalPending::FsmCondition(current),
                        leaf,
                        LeafKind::Condition,
                        false,
                    );
                }
                RegionRequest::Fsm(FsmRequest::Action(leaf)) => {
                    return self.yield_leaf(
                        ExternalPending::FsmAction(current),
                        leaf,
                        LeafKind::Action,
                        false,
                    );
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
                    self.pending = Some(ExternalPending::FsmStateChange(current));
                    return Ok(VmYield::StateChanged(VmStateChange::from(change)));
                }
                RegionRequest::Bt(BtRequest::Condition { leaf, just_entered }) => {
                    return self.yield_leaf(
                        ExternalPending::BtCondition(current),
                        leaf,
                        LeafKind::Condition,
                        just_entered,
                    );
                }
                RegionRequest::Bt(BtRequest::Task { leaf, just_entered }) => {
                    return self.yield_leaf(
                        ExternalPending::BtTask(current),
                        leaf,
                        LeafKind::Task,
                        just_entered,
                    );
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
                RegionRequest::Bt(BtRequest::LeafAbort { leaf }) => {
                    self.pending = Some(ExternalPending::BtLeafAbort(current));
                    return Ok(VmYield::LeafAborted(leaf_index(leaf)?));
                }
                RegionRequest::Fsm(FsmRequest::Complete(_))
                | RegionRequest::Bt(BtRequest::Complete(_)) => {
                    unreachable!("completion was handled before request dispatch")
                }
            }
        }
    }

    fn yield_leaf(
        &mut self,
        pending: ExternalPending,
        leaf: crate::LeafId,
        kind: LeafKind,
        just_entered: bool,
    ) -> Result<VmYield, VmError> {
        self.pending = Some(pending);
        Ok(VmYield::Leaf(LeafRequest {
            index: leaf_index(leaf)?,
            kind,
            just_entered,
        }))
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
            Continuation::FsmBodyTick { child: _, .. } => {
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
            Continuation::BtRunTick { child: _, .. } => {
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

    fn finish_top(&mut self, completion: RegionCompletion) -> Result<TopCompletion, VmError> {
        let operation = self
            .operation
            .take()
            .expect("behavior operation disappeared");
        match operation.top {
            TopOperation::Tick => {
                let RegionCompletion::Tick(status) = completion else {
                    return Err(VmError::RuntimeInvariant(
                        "root tick completed with the wrong operation",
                    ));
                };
                self.status = status;
                Ok(TopCompletion::Yield(VmYield::Complete(status)))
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
                self.graph = graph;
                self.graph_revision = self.graph_revision.wrapping_add(1).max(1);
                self.arena = RuntimeArena::new(&self.graph);
                self.status = LayerStatus::Running;
                if let Some(state) = preserve_state {
                    if let Some(state_id) = self.root_state_id(&state) {
                        let root = self.arena.root();
                        let request = self.arena.begin_force(root, state_id)?;
                        self.operation = Some(Operation {
                            current: root,
                            continuations: Vec::new(),
                            top: TopOperation::SwapForce,
                        });
                        return Ok(TopCompletion::Continue(request));
                    }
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

impl Continuation {
    fn parent(self) -> RuntimeId {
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

fn leaf_index(leaf: crate::LeafId) -> Result<u32, VmError> {
    u32::try_from(leaf.index())
        .map_err(|_| VmError::RuntimeInvariant("leaf index exceeds the VM wire range"))
}
