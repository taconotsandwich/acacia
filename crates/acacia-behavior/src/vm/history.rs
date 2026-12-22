use std::num::NonZeroUsize;
use std::sync::Arc;

use acacia_core::{OverflowPolicy, RingBuffer};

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

const HISTORY_LIMIT: NonZeroUsize = NonZeroUsize::new(BEHAVIOR_HISTORY_CAPACITY).unwrap();

#[derive(Clone, Debug)]
pub(super) struct History {
    records: RingBuffer<HistoryRecord>,
    next_sequence: u64,
}

impl Default for History {
    fn default() -> Self {
        Self {
            records: RingBuffer::new(HISTORY_LIMIT, OverflowPolicy::OverwriteOldest),
            next_sequence: 0,
        }
    }
}

impl History {
    pub(super) fn records(&self) -> impl Iterator<Item = &HistoryRecord> {
        (0..self.records.len()).map(|index| &self.records[index])
    }

    fn push(&mut self, graph: &Arc<BehaviorGraph>, event: HistoryEvent) {
        let record = HistoryRecord {
            sequence: self.next_sequence,
            graph: Arc::clone(graph),
            event,
        };
        // A full history drops its oldest record, so the push always lands.
        let _ = self.records.push(record);
        self.next_sequence += 1;
    }
}

impl BehaviorVm {
    pub(super) fn record(&mut self, event: HistoryEvent) {
        self.history.push(&self.graph, event);
    }
}
