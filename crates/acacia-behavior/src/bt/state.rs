use crate::{AbortPolicy, BtNode, BtNodeKind, LayerStatus, LeafId, ParallelPolicy, RegionId};

use super::{BtRequest, BtRuntimeNodeId};

#[derive(Clone, Debug)]
pub(super) struct RuntimeNode {
    pub kind: BtNodeKind,
    pub children: Vec<BtRuntimeNodeId>,
    pub leaf: Option<LeafId>,
    pub region: Option<RegionId>,
    pub parallel_policy: ParallelPolicy,
    pub abort_policy: AbortPolicy,
    pub repeat_count: i32,
    pub seconds: f32,
    pub path: String,
    pub last_status: LayerStatus,
    pub active: bool,
    pub cursor: usize,
    pub completed: i32,
    pub elapsed: f32,
    pub primed: bool,
    pub done: Vec<bool>,
    pub results: Vec<LayerStatus>,
}

impl RuntimeNode {
    fn new(node: &BtNode, path: String) -> Self {
        let child_count = node.children().len();
        Self {
            kind: node.kind(),
            children: Vec::with_capacity(child_count),
            leaf: node.leaf_name(),
            region: node.region(),
            parallel_policy: node.parallel_policy(),
            abort_policy: node.abort_policy(),
            repeat_count: node.repeat_count(),
            seconds: node.seconds(),
            path,
            last_status: LayerStatus::Running,
            active: false,
            cursor: 0,
            completed: 0,
            elapsed: 0.0,
            primed: false,
            done: vec![false; child_count],
            results: vec![LayerStatus::Running; child_count],
        }
    }

    pub fn reset(&mut self) {
        self.last_status = LayerStatus::Running;
        self.active = false;
        self.cursor = 0;
        self.completed = 0;
        self.elapsed = 0.0;
        self.primed = false;
        self.done.fill(false);
        self.results.fill(LayerStatus::Running);
    }
}

pub(super) fn flatten(root: &BtNode) -> Vec<RuntimeNode> {
    fn visit(node: &BtNode, path: String, output: &mut Vec<RuntimeNode>) -> BtRuntimeNodeId {
        let id = BtRuntimeNodeId::from_index(output.len());
        output.push(RuntimeNode::new(node, path.clone()));

        let mut children = Vec::with_capacity(node.children().len());
        for (index, child) in node.children().iter().enumerate() {
            children.push(visit(child, format!("{path}/{index}"), output));
        }
        output[id.index()].children = children;
        id
    }

    let mut nodes = Vec::new();
    visit(root, "0".to_owned(), &mut nodes);
    nodes
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Tick {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    SequenceContinue {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    SequenceAfterChild {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    SelectorPrecheck {
        node: BtRuntimeNodeId,
        delta_time: f32,
        candidate: usize,
    },
    SelectorAfterPrecheck {
        node: BtRuntimeNodeId,
        delta_time: f32,
        candidate: usize,
        current: usize,
    },
    SelectorAfterPreempt {
        node: BtRuntimeNodeId,
        delta_time: f32,
        candidate: usize,
    },
    SelectorContinue {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    SelectorAfterChild {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    ParallelVisit {
        node: BtRuntimeNodeId,
        delta_time: f32,
        index: usize,
    },
    ParallelAfterChild {
        node: BtRuntimeNodeId,
        delta_time: f32,
        index: usize,
    },
    ParallelResolve {
        node: BtRuntimeNodeId,
    },
    ParallelAbortUnfinished {
        node: BtRuntimeNodeId,
        index: usize,
    },
    ParallelFinish {
        node: BtRuntimeNodeId,
        status: LayerStatus,
    },
    InvertAfterChild {
        node: BtRuntimeNodeId,
    },
    RepeatAfterChild {
        node: BtRuntimeNodeId,
    },
    CooldownAfterChild {
        node: BtRuntimeNodeId,
    },
    TimeoutAfterChild {
        node: BtRuntimeNodeId,
    },
    TimeoutAfterAbort {
        node: BtRuntimeNodeId,
    },
    GuardAfterCondition {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    GuardAfterChild {
        node: BtRuntimeNodeId,
    },
    GuardAfterAbort {
        node: BtRuntimeNodeId,
    },
    ConditionAfter {
        node: BtRuntimeNodeId,
    },
    TaskAfter {
        node: BtRuntimeNodeId,
    },
    RunAfterCreate {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    RunAfterTick {
        node: BtRuntimeNodeId,
    },
    RunAfterTerminalAbort {
        node: BtRuntimeNodeId,
        status: LayerStatus,
    },
    ShouldAbort {
        node: BtRuntimeNodeId,
    },
    ShouldAbortChildren {
        node: BtRuntimeNodeId,
        index: usize,
    },
    ShouldAbortAfterChild {
        node: BtRuntimeNodeId,
        index: usize,
    },
    ShouldAbortAfterGuard,
    Abort {
        node: BtRuntimeNodeId,
    },
    AbortChildren {
        node: BtRuntimeNodeId,
        index: usize,
    },
    AbortFinish {
        node: BtRuntimeNodeId,
    },
    RunFinishAbort {
        node: BtRuntimeNodeId,
    },
    ResetAll,
    CompleteTick,
    CompleteAbort,
    CompleteReset,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Value {
    Status(LayerStatus),
    Bool(bool),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Pending {
    Condition,
    Task,
    RunCreate,
    RunTick,
    RunAbort,
    LeafAbort,
}

#[derive(Clone, Debug)]
pub(super) struct Operation {
    pub actions: Vec<Action>,
    pub value: Option<Value>,
    pub pending: Option<Pending>,
}

impl Operation {
    pub fn new(actions: Vec<Action>) -> Self {
        Self {
            actions,
            value: None,
            pending: None,
        }
    }
}

pub(super) type Yielded = (BtRequest, Pending);
