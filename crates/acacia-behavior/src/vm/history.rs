use std::collections::VecDeque;
use std::sync::Arc;

use crate::{BehaviorGraph, ExitCause, LayerStatus, LeafId, RegionId, StateId};

use super::{BehaviorVm, ExecutionId};

/// How many events a VM remembers. Each is a few ids and a reference to a graph, so a brain keeps
/// this much whether anyone is looking or not.
pub const BEHAVIOR_HISTORY_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug)]
pub(super) enum HistoryEvent {
    TaskStarted {
        region: RegionId,
        node: usize,
        leaf: LeafId,
        execution: ExecutionId,
    },
    TaskExited {
        region: RegionId,
        node: usize,
        leaf: LeafId,
        execution: ExecutionId,
        status: LayerStatus,
        cause: ExitCause,
    },
    Transition {
        region: RegionId,
        from: Option<StateId>,
        to: StateId,
        forced: bool,
        execution: ExecutionId,
    },
    RootCompleted(LayerStatus),
    Finished(LayerStatus),
    Stopped(ExitCause),
    Reset,
    Replaced,
}

#[derive(Clone, Debug)]
pub(super) struct HistoryRecord {
    pub(super) sequence: u64,
    /// The graph this event's ids index, which a swap may have replaced since.
    pub(super) graph: Arc<BehaviorGraph>,
    pub(super) event: HistoryEvent,
}

#[derive(Clone, Debug, Default)]
pub(super) struct History {
    records: VecDeque<HistoryRecord>,
    next_sequence: u64,
}

impl History {
    pub(super) fn records(&self) -> impl Iterator<Item = &HistoryRecord> {
        self.records.iter()
    }

    fn push(&mut self, graph: &Arc<BehaviorGraph>, event: HistoryEvent) {
        if self.records.len() == BEHAVIOR_HISTORY_CAPACITY {
            self.records.pop_front();
        }
        self.records.push_back(HistoryRecord {
            sequence: self.next_sequence,
            graph: Arc::clone(graph),
            event,
        });
        self.next_sequence += 1;
    }
}

impl BehaviorVm {
    pub(super) fn record(&mut self, event: HistoryEvent) {
        self.history.push(&self.graph, event);
    }
}
