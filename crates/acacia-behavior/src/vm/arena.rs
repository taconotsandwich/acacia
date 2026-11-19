use std::collections::HashMap;

use crate::bt::{
    BtCompletion, BtRegionRuntime, BtRequest, BtResponse, BtRuntimeError, BtRuntimeNodeId,
};
use crate::fsm::{FsmCompletion, FsmError, FsmRequest, FsmResponse, FsmRuntime};
use crate::{BehaviorGraph, RegionBody, RegionId, StateId};

use super::{ExecutionId, VmError, VmStateChange};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RuntimeId(usize);

#[derive(Clone, Debug)]
pub(super) struct RuntimeArena {
    entries: Vec<Option<RuntimeEntry>>,
    free: Vec<usize>,
    root: RuntimeId,
}

#[derive(Clone, Debug)]
pub(super) struct RuntimeEntry {
    pub(super) region: RegionId,
    pub(super) machine: RegionMachine,
    pub(super) fsm_body: Option<RuntimeId>,
    pub(super) state_execution: Option<ExecutionId>,
    bt_runs: HashMap<BtRuntimeNodeId, RuntimeId>,
    bt_tasks: HashMap<BtRuntimeNodeId, ExecutionId>,
}

#[derive(Clone, Debug)]
pub(super) enum RegionMachine {
    Fsm(FsmRuntime),
    Bt(BtRegionRuntime),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RegionRequest {
    Fsm(FsmRequest),
    Bt(BtRequest),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RegionCompletion {
    Tick(crate::LayerStatus),
    ForceState,
    Abort,
    Reset,
}

impl RuntimeArena {
    /// Whether a task or state activation with this identity is still alive.
    pub(super) fn holds_execution(&self, execution: ExecutionId) -> bool {
        self.entries.iter().flatten().any(|entry| {
            entry.state_execution == Some(execution)
                || entry.bt_tasks.values().any(|held| *held == execution)
        })
    }

    pub(super) fn new(graph: &BehaviorGraph) -> Self {
        let mut arena = Self {
            entries: Vec::new(),
            free: Vec::new(),
            root: RuntimeId(0),
        };
        arena.root = arena.insert_region(graph, graph.root_region());
        arena
    }

    pub(super) fn root(&self) -> RuntimeId {
        self.root
    }

    pub(super) fn entry(&self, id: RuntimeId) -> &RuntimeEntry {
        self.entries[id.0]
            .as_ref()
            .expect("behavior runtime entry is missing")
    }

    pub(super) fn entry_mut(&mut self, id: RuntimeId) -> &mut RuntimeEntry {
        self.entries[id.0]
            .as_mut()
            .expect("behavior runtime entry is missing")
    }

    pub(super) fn insert_region(&mut self, graph: &BehaviorGraph, region: RegionId) -> RuntimeId {
        let machine = match graph.region(region).body() {
            RegionBody::Fsm(definition) => RegionMachine::Fsm(FsmRuntime::new(region, definition)),
            RegionBody::BehaviorTree(root) => RegionMachine::Bt(BtRegionRuntime::new(root)),
        };
        let entry = RuntimeEntry {
            region,
            machine,
            fsm_body: None,
            state_execution: None,
            bt_runs: HashMap::new(),
            bt_tasks: HashMap::new(),
        };

        if let Some(index) = self.free.pop() {
            self.entries[index] = Some(entry);
            RuntimeId(index)
        } else {
            let id = RuntimeId(self.entries.len());
            self.entries.push(Some(entry));
            id
        }
    }

    pub(super) fn remove(&mut self, id: RuntimeId) {
        let entry = self.entries[id.0]
            .take()
            .expect("behavior runtime entry was already removed");
        debug_assert!(entry.fsm_body.is_none());
        debug_assert!(entry.bt_runs.is_empty());
        debug_assert!(entry.bt_tasks.is_empty());
        self.free.push(id.0);
    }

    pub(super) fn begin_tick(
        &mut self,
        id: RuntimeId,
        delta_time: f32,
    ) -> Result<RegionRequest, VmError> {
        match &mut self.entry_mut(id).machine {
            RegionMachine::Fsm(runtime) => runtime
                .begin_tick(delta_time)
                .map(RegionRequest::Fsm)
                .map_err(map_fsm_error),
            RegionMachine::Bt(runtime) => runtime
                .begin_tick(delta_time)
                .map(RegionRequest::Bt)
                .map_err(map_bt_error),
        }
    }

    pub(super) fn begin_abort(&mut self, id: RuntimeId) -> Result<RegionRequest, VmError> {
        match &mut self.entry_mut(id).machine {
            RegionMachine::Fsm(runtime) => runtime
                .abort()
                .map(RegionRequest::Fsm)
                .map_err(map_fsm_error),
            RegionMachine::Bt(runtime) => Ok(RegionRequest::Bt(runtime.begin_abort())),
        }
    }

    pub(super) fn begin_reset(&mut self, id: RuntimeId) -> Result<RegionRequest, VmError> {
        match &mut self.entry_mut(id).machine {
            RegionMachine::Fsm(runtime) => runtime
                .reset()
                .map(RegionRequest::Fsm)
                .map_err(map_fsm_error),
            RegionMachine::Bt(runtime) => Ok(RegionRequest::Bt(runtime.begin_reset())),
        }
    }

    pub(super) fn begin_force(
        &mut self,
        id: RuntimeId,
        state: StateId,
    ) -> Result<RegionRequest, VmError> {
        match &mut self.entry_mut(id).machine {
            RegionMachine::Fsm(runtime) => runtime
                .force_state(state)
                .map(RegionRequest::Fsm)
                .map_err(map_fsm_error),
            RegionMachine::Bt(_) => Err(VmError::RuntimeInvariant(
                "force target is not an FSM runtime",
            )),
        }
    }

    pub(super) fn resume_fsm(
        &mut self,
        id: RuntimeId,
        response: FsmResponse,
    ) -> Result<RegionRequest, VmError> {
        let RegionMachine::Fsm(runtime) = &mut self.entry_mut(id).machine else {
            return Err(VmError::RuntimeInvariant(
                "FSM response targeted a behavior-tree runtime",
            ));
        };
        runtime
            .resume(response)
            .map(RegionRequest::Fsm)
            .map_err(map_fsm_error)
    }

    pub(super) fn resume_bt(
        &mut self,
        id: RuntimeId,
        response: BtResponse,
    ) -> Result<RegionRequest, VmError> {
        let RegionMachine::Bt(runtime) = &mut self.entry_mut(id).machine else {
            return Err(VmError::RuntimeInvariant(
                "behavior-tree response targeted an FSM runtime",
            ));
        };
        runtime
            .resume(response)
            .map(RegionRequest::Bt)
            .map_err(map_bt_error)
    }

    pub(super) fn cancel(&mut self, id: RuntimeId) -> Result<(), VmError> {
        match &mut self.entry_mut(id).machine {
            RegionMachine::Fsm(runtime) => runtime.cancel_operation().map_err(map_fsm_error),
            RegionMachine::Bt(runtime) => runtime.cancel_operation().map_err(map_bt_error),
        }
    }

    pub(super) fn attach_fsm_body(&mut self, parent: RuntimeId, child: RuntimeId) {
        let slot = &mut self.entry_mut(parent).fsm_body;
        assert!(
            slot.replace(child).is_none(),
            "FSM body runtime already exists"
        );
    }

    pub(super) fn fsm_body(&self, parent: RuntimeId) -> Option<RuntimeId> {
        self.entry(parent).fsm_body
    }

    pub(super) fn detach_fsm_body(&mut self, parent: RuntimeId, child: RuntimeId) {
        let removed = self.entry_mut(parent).fsm_body.take();
        assert_eq!(removed, Some(child), "FSM body runtime does not match");
    }

    pub(super) fn attach_bt_run(
        &mut self,
        parent: RuntimeId,
        node: BtRuntimeNodeId,
        child: RuntimeId,
    ) {
        let previous = self.entry_mut(parent).bt_runs.insert(node, child);
        assert!(previous.is_none(), "Run node runtime already exists");
    }

    pub(super) fn bt_run(&self, parent: RuntimeId, node: BtRuntimeNodeId) -> Option<RuntimeId> {
        self.entry(parent).bt_runs.get(&node).copied()
    }

    pub(super) fn detach_bt_run(
        &mut self,
        parent: RuntimeId,
        node: BtRuntimeNodeId,
        child: RuntimeId,
    ) {
        let removed = self.entry_mut(parent).bt_runs.remove(&node);
        assert_eq!(removed, Some(child), "Run node runtime does not match");
    }

    pub(super) fn bt_task(&self, parent: RuntimeId, node: BtRuntimeNodeId) -> Option<ExecutionId> {
        self.entry(parent).bt_tasks.get(&node).copied()
    }

    pub(super) fn begin_bt_task(
        &mut self,
        parent: RuntimeId,
        node: BtRuntimeNodeId,
        execution: ExecutionId,
    ) {
        let previous = self.entry_mut(parent).bt_tasks.insert(node, execution);
        assert!(previous.is_none(), "task node already has an execution");
    }

    pub(super) fn end_bt_task(
        &mut self,
        parent: RuntimeId,
        node: BtRuntimeNodeId,
    ) -> Option<ExecutionId> {
        self.entry_mut(parent).bt_tasks.remove(&node)
    }

    /// The tasks this tree has running, in node order.
    pub(super) fn bt_active_tasks(&self, parent: RuntimeId) -> Vec<(BtRuntimeNodeId, ExecutionId)> {
        let mut tasks: Vec<_> = self
            .entry(parent)
            .bt_tasks
            .iter()
            .map(|(node, execution)| (*node, *execution))
            .collect();
        tasks.sort_unstable_by_key(|(node, _)| *node);
        tasks
    }

    /// The regions this one's `Run` nodes hold open, in node order.
    pub(super) fn bt_run_children(&self, parent: RuntimeId) -> Vec<RuntimeId> {
        let mut runs: Vec<_> = self.entry(parent).bt_runs.iter().collect();
        runs.sort_unstable_by_key(|(node, _)| **node);
        runs.into_iter().map(|(_, child)| *child).collect()
    }

    /// Every active runtime of `target`, through state bodies and `Run` nodes. More than one means
    /// `Run` nodes hold the same region open side by side.
    pub(super) fn active_runtimes(&self, target: RegionId) -> Vec<RuntimeId> {
        let mut found = Vec::new();
        let mut pending = vec![self.root];
        while let Some(current) = pending.pop() {
            let entry = self.entry(current);
            if entry.region == target {
                found.push(current);
            }
            pending.extend(entry.fsm_body);
            pending.extend(entry.bt_runs.values().copied());
        }
        found
    }
}

impl RegionRequest {
    pub(super) fn completion(self) -> Option<RegionCompletion> {
        match self {
            Self::Fsm(FsmRequest::Complete(completion)) => Some(match completion {
                FsmCompletion::Tick(status) => RegionCompletion::Tick(status),
                FsmCompletion::ForceState => RegionCompletion::ForceState,
                FsmCompletion::Abort => RegionCompletion::Abort,
                FsmCompletion::Reset => RegionCompletion::Reset,
            }),
            Self::Bt(BtRequest::Complete(completion)) => Some(match completion {
                BtCompletion::Tick(status) => RegionCompletion::Tick(status),
                BtCompletion::Abort => RegionCompletion::Abort,
                BtCompletion::Reset => RegionCompletion::Reset,
            }),
            _ => None,
        }
    }
}

impl VmStateChange {
    pub(super) fn new(change: crate::fsm::FsmStateChange, execution: ExecutionId) -> Self {
        Self {
            region: change.region,
            from: change.from,
            to: change.to,
            priority: change.priority,
            forced: change.forced,
            execution,
        }
    }
}

fn map_fsm_error(error: FsmError) -> VmError {
    match error {
        FsmError::Busy => VmError::Busy,
        FsmError::InvalidDeltaTime => VmError::InvalidDeltaTime,
        _ => VmError::RuntimeInvariant("FSM coroutine rejected an internal operation"),
    }
}

fn map_bt_error(error: BtRuntimeError) -> VmError {
    match error {
        BtRuntimeError::Busy => VmError::Busy,
        BtRuntimeError::InvalidDeltaTime => VmError::InvalidDeltaTime,
        _ => VmError::RuntimeInvariant("behavior-tree coroutine rejected an internal operation"),
    }
}
