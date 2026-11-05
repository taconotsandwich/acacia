use crate::{LayerStatus, ParallelPolicy};

use super::BtRuntimeNodeId;
use super::runtime::BtRegionRuntime;
use super::state::{Action, Yielded};

impl BtRegionRuntime {
    pub(super) fn sequence_continue(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
    ) -> Option<Yielded> {
        let cursor = self.node(node).cursor;
        if cursor == self.node(node).children.len() {
            self.node_mut(node).active = false;
            self.finish_status(node, LayerStatus::Success);
            return None;
        }

        let child = self.node(node).children[cursor];
        self.push(Action::SequenceAfterChild { node, delta_time });
        self.push(Action::Tick {
            node: child,
            delta_time,
        });
        None
    }

    pub(super) fn sequence_after_child(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
    ) -> Option<Yielded> {
        match self.take_status() {
            LayerStatus::Running => self.finish_status(node, LayerStatus::Running),
            LayerStatus::Failure => {
                self.node_mut(node).active = false;
                self.finish_status(node, LayerStatus::Failure);
            }
            LayerStatus::Success => {
                self.node_mut(node).cursor += 1;
                self.push(Action::SequenceContinue { node, delta_time });
            }
        }
        None
    }

    pub(super) fn selector_precheck(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
        candidate: usize,
    ) -> Option<Yielded> {
        let current = self.node(node).cursor;
        if candidate >= current {
            self.push(Action::SelectorContinue { node, delta_time });
            return None;
        }

        let child = self.node(node).children[candidate];
        self.push(Action::SelectorAfterPrecheck {
            node,
            delta_time,
            candidate,
            current,
        });
        self.push(Action::ShouldAbort { node: child });
        None
    }

    pub(super) fn selector_after_precheck(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
        candidate: usize,
        current: usize,
    ) -> Option<Yielded> {
        if self.take_bool() {
            let current_child = self.node(node).children[current];
            self.push(Action::SelectorAfterPreempt {
                node,
                delta_time,
                candidate,
            });
            self.push(Action::Abort {
                node: current_child,
            });
        } else {
            self.push(Action::SelectorPrecheck {
                node,
                delta_time,
                candidate: candidate + 1,
            });
        }
        None
    }

    pub(super) fn selector_continue(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
    ) -> Option<Yielded> {
        let cursor = self.node(node).cursor;
        if cursor == self.node(node).children.len() {
            self.node_mut(node).active = false;
            self.finish_status(node, LayerStatus::Failure);
            return None;
        }

        let child = self.node(node).children[cursor];
        self.push(Action::SelectorAfterChild { node, delta_time });
        self.push(Action::Tick {
            node: child,
            delta_time,
        });
        None
    }

    pub(super) fn selector_after_child(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
    ) -> Option<Yielded> {
        match self.take_status() {
            LayerStatus::Running => self.finish_status(node, LayerStatus::Running),
            LayerStatus::Success => {
                self.node_mut(node).active = false;
                self.finish_status(node, LayerStatus::Success);
            }
            LayerStatus::Failure => {
                self.node_mut(node).cursor += 1;
                self.push(Action::SelectorContinue { node, delta_time });
            }
        }
        None
    }

    pub(super) fn parallel_visit(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
        index: usize,
    ) -> Option<Yielded> {
        if index == self.node(node).children.len() {
            self.push(Action::ParallelResolve { node });
        } else if self.node(node).done[index] {
            self.push(Action::ParallelVisit {
                node,
                delta_time,
                index: index + 1,
            });
        } else {
            let child = self.node(node).children[index];
            self.push(Action::ParallelAfterChild {
                node,
                delta_time,
                index,
            });
            self.push(Action::Tick {
                node: child,
                delta_time,
            });
        }
        None
    }

    pub(super) fn parallel_after_child(
        &mut self,
        node: BtRuntimeNodeId,
        delta_time: f32,
        index: usize,
    ) -> Option<Yielded> {
        let status = self.take_status();
        if status != LayerStatus::Running {
            let runtime = self.node_mut(node);
            runtime.done[index] = true;
            runtime.results[index] = status;
        }
        self.push(Action::ParallelVisit {
            node,
            delta_time,
            index: index + 1,
        });
        None
    }

    pub(super) fn parallel_resolve(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        let runtime = self.node(node);
        let successes = runtime
            .done
            .iter()
            .zip(&runtime.results)
            .filter(|(done, result)| **done && **result == LayerStatus::Success)
            .count();
        let failures = runtime
            .done
            .iter()
            .zip(&runtime.results)
            .filter(|(done, result)| **done && **result != LayerStatus::Success)
            .count();
        let child_count = runtime.children.len();
        let status = match runtime.parallel_policy {
            ParallelPolicy::RequireOne if successes > 0 => Some(LayerStatus::Success),
            ParallelPolicy::RequireOne if failures == child_count => Some(LayerStatus::Failure),
            ParallelPolicy::RequireAll if failures > 0 => Some(LayerStatus::Failure),
            ParallelPolicy::RequireAll if successes == child_count => Some(LayerStatus::Success),
            _ => None,
        };

        if let Some(status) = status {
            self.push(Action::ParallelFinish { node, status });
            self.push(Action::ParallelAbortUnfinished { node, index: 0 });
        } else {
            self.finish_status(node, LayerStatus::Running);
        }
        None
    }

    pub(super) fn parallel_abort_unfinished(
        &mut self,
        node: BtRuntimeNodeId,
        mut index: usize,
    ) -> Option<Yielded> {
        while index < self.node(node).children.len() && self.node(node).done[index] {
            index += 1;
        }
        if index < self.node(node).children.len() {
            let child = self.node(node).children[index];
            self.push(Action::ParallelAbortUnfinished {
                node,
                index: index + 1,
            });
            self.push(Action::Abort { node: child });
        }
        None
    }
}
