use crate::{
    BehaviorGraph, BtNodeKind, ExecutionPhase, ExitCause, LayerStatus, LeafKind, RegionBody,
    RegionId, StateId,
};

use super::arena::{RegionMachine, RuntimeId};
use super::history::{HistoryEvent, HistoryRecord};
use super::{BehaviorVm, ExecutionId, VmError};

/// The authored document and revision a running graph was compiled from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceRevision {
    pub graph: u128,
    pub revision: u64,
}

/// Everything a VM can say about itself, without running any leaf. Unlike
/// [`BehaviorSnapshot`](crate::BehaviorSnapshot), which reports one tree, each node here names its
/// region, so trees under `Run` are covered and their paths cannot collide.
#[derive(Clone, Debug, PartialEq)]
pub struct BehaviorInspection {
    pub source: Option<SourceRevision>,
    pub status: LayerStatus,
    pub phase: ExecutionPhase,
    pub paused: bool,
    pub states: Vec<InspectedState>,
    pub tasks: Vec<InspectedTask>,
    pub nodes: Vec<InspectedNode>,
    pub conditions: Vec<InspectedCondition>,
    pub history: Vec<BehaviorHistoryEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectedState {
    pub region: String,
    pub state: String,
    pub execution: Option<ExecutionId>,
    pub source: Option<u128>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectedTask {
    pub region: String,
    pub path: String,
    pub leaf: String,
    pub execution: ExecutionId,
    pub source: Option<u128>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectedNode {
    pub region: String,
    pub path: String,
    pub kind: BtNodeKind,
    pub status: LayerStatus,
    pub source: Option<u128>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectedCondition {
    pub leaf: u32,
    pub name: String,
    pub forced: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BehaviorHistoryEntry {
    pub sequence: u64,
    /// The graph that was running then, which a replacement may have ended since.
    pub graph: Option<SourceRevision>,
    pub event: BehaviorHistoryEvent,
    pub execution: Option<ExecutionId>,
    pub source: Option<u128>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BehaviorHistoryEvent {
    TaskStarted {
        region: String,
        leaf: String,
    },
    TaskExited {
        region: String,
        leaf: String,
        status: LayerStatus,
        cause: ExitCause,
    },
    Transition {
        region: String,
        from: Option<String>,
        to: String,
        forced: bool,
    },
    RootCompleted(LayerStatus),
    Finished(LayerStatus),
    Stopped(ExitCause),
    Reset,
    Replaced,
}

impl BehaviorVm {
    pub fn inspect(&self) -> BehaviorInspection {
        let mut inspection = BehaviorInspection {
            source: source_revision(&self.graph),
            status: self.status(),
            phase: self.phase(),
            paused: self.is_paused(),
            states: Vec::new(),
            tasks: Vec::new(),
            nodes: Vec::new(),
            conditions: self.inspect_conditions(),
            history: self.history.records().map(history_entry).collect(),
        };
        self.inspect_runtime(self.arena.root(), &mut inspection);
        inspection
    }

    /// Answer a condition leaf here rather than asking managed code, until told otherwise. `None`
    /// hands the leaf back. A graph replacement forgets every answer, since leaf indices are the
    /// old graph's.
    pub fn force_condition(&mut self, leaf: u32, value: Option<bool>) -> Result<(), VmError> {
        let is_condition = self
            .graph
            .required_leaves()
            .get(leaf as usize)
            .is_some_and(|requirement| requirement.kind() == LeafKind::Condition);
        if !is_condition {
            return Err(VmError::NotACondition(leaf));
        }
        self.forced_conditions.retain(|(held, _)| *held != leaf);
        if let Some(value) = value {
            self.forced_conditions.push((leaf, value));
        }
        Ok(())
    }

    pub(super) fn forced_condition(&self, leaf: crate::LeafId) -> Option<bool> {
        self.forced_conditions
            .iter()
            .find(|(held, _)| *held as usize == leaf.index())
            .map(|(_, value)| *value)
    }

    fn inspect_conditions(&self) -> Vec<InspectedCondition> {
        self.graph
            .required_leaves()
            .iter()
            .enumerate()
            .filter(|(_, requirement)| requirement.kind() == LeafKind::Condition)
            .map(|(index, requirement)| InspectedCondition {
                leaf: index as u32,
                name: requirement.name().to_owned(),
                forced: self
                    .forced_conditions
                    .iter()
                    .find(|(held, _)| *held as usize == index)
                    .map(|(_, value)| *value),
            })
            .collect()
    }

    fn inspect_runtime(&self, runtime_id: RuntimeId, out: &mut BehaviorInspection) {
        let graph = &*self.graph;
        let source = graph.source();
        let entry = self.arena.entry(runtime_id);
        let region = graph.region(entry.region);
        match &entry.machine {
            RegionMachine::Fsm(runtime) => {
                let Some(current) = runtime.current_state() else {
                    return;
                };
                out.states.push(InspectedState {
                    region: region.name().to_owned(),
                    state: state_name(graph, entry.region, current),
                    execution: entry.state_execution,
                    source: source.map(|source| source.state(entry.region, current)),
                });
                if let Some(body) = entry.fsm_body {
                    self.inspect_runtime(body, out);
                }
            }
            RegionMachine::Bt(runtime) => {
                for (index, node) in runtime.snapshot().into_iter().enumerate() {
                    out.nodes.push(InspectedNode {
                        region: region.name().to_owned(),
                        path: node.path,
                        kind: node.kind,
                        status: node.status,
                        source: source.map(|source| source.node(entry.region, index)),
                    });
                }
                for (node, execution) in self.arena.bt_active_tasks(runtime_id) {
                    let leaf = runtime.node_leaf(node).map_or_else(String::new, |leaf| {
                        graph.required_leaves()[leaf.index()].name().to_owned()
                    });
                    out.tasks.push(InspectedTask {
                        region: region.name().to_owned(),
                        path: runtime.node_path(node).to_owned(),
                        leaf,
                        execution,
                        source: source.map(|source| source.node(entry.region, node.index())),
                    });
                }
                for child in self.arena.bt_run_children(runtime_id) {
                    self.inspect_runtime(child, out);
                }
            }
        }
    }
}

fn source_revision(graph: &BehaviorGraph) -> Option<SourceRevision> {
    graph.source().map(|source| SourceRevision {
        graph: source.graph(),
        revision: source.revision(),
    })
}

fn state_name(graph: &BehaviorGraph, region: RegionId, state: StateId) -> String {
    let RegionBody::Fsm(definition) = graph.region(region).body() else {
        unreachable!("a state belongs to a state machine region");
    };
    definition.state(state).name().to_owned()
}

fn history_entry(record: &HistoryRecord) -> BehaviorHistoryEntry {
    let graph = &*record.graph;
    let source = graph.source();
    let region_name = |region: RegionId| graph.region(region).name().to_owned();
    let leaf_name = |leaf: crate::LeafId| graph.required_leaves()[leaf.index()].name().to_owned();
    let (event, execution, element) = match record.event {
        HistoryEvent::TaskStarted {
            region,
            node,
            leaf,
            execution,
        } => (
            BehaviorHistoryEvent::TaskStarted {
                region: region_name(region),
                leaf: leaf_name(leaf),
            },
            Some(execution),
            source.map(|source| source.node(region, node)),
        ),
        HistoryEvent::TaskExited {
            region,
            node,
            leaf,
            execution,
            status,
            cause,
        } => (
            BehaviorHistoryEvent::TaskExited {
                region: region_name(region),
                leaf: leaf_name(leaf),
                status,
                cause,
            },
            Some(execution),
            source.map(|source| source.node(region, node)),
        ),
        HistoryEvent::Transition {
            region,
            from,
            to,
            forced,
            execution,
        } => (
            BehaviorHistoryEvent::Transition {
                region: region_name(region),
                from: from.map(|state| state_name(graph, region, state)),
                to: state_name(graph, region, to),
                forced,
            },
            Some(execution),
            source.map(|source| source.state(region, to)),
        ),
        HistoryEvent::RootCompleted(status) => {
            (BehaviorHistoryEvent::RootCompleted(status), None, None)
        }
        HistoryEvent::Finished(status) => (BehaviorHistoryEvent::Finished(status), None, None),
        HistoryEvent::Stopped(cause) => (BehaviorHistoryEvent::Stopped(cause), None, None),
        HistoryEvent::Reset => (BehaviorHistoryEvent::Reset, None, None),
        HistoryEvent::Replaced => (BehaviorHistoryEvent::Replaced, None, None),
    };
    BehaviorHistoryEntry {
        sequence: record.sequence,
        graph: source_revision(graph),
        event,
        execution,
        source: element,
    }
}
