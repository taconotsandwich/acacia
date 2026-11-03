use crate::{AbortPolicy, BtNodeKind, LayerStatus};

use super::runtime::BtRegionRuntime;
use super::state::{Action, Pending, Yielded};
use super::{BtRequest, BtRuntimeNodeId};

impl BtRegionRuntime {
    pub(super) fn drive_tick_action(&mut self, action: Action) -> Option<Yielded> {
        match action {
            Action::Tick { node, delta_time } => self.tick_node(node, delta_time),
            Action::SequenceContinue { node, delta_time } => {
                self.sequence_continue(node, delta_time)
            }
            Action::SequenceAfterChild { node, delta_time } => {
                self.sequence_after_child(node, delta_time)
            }
            Action::SelectorPrecheck {
                node,
                delta_time,
                candidate,
            } => self.selector_precheck(node, delta_time, candidate),
            Action::SelectorAfterPrecheck {
                node,
                delta_time,
                candidate,
                current,
            } => self.selector_after_precheck(node, delta_time, candidate, current),
            Action::SelectorAfterPreempt {
                node,
                delta_time,
                candidate,
            } => {
                self.node_mut(node).cursor = candidate;
                self.push(Action::SelectorContinue { node, delta_time });
                None
            }
            Action::SelectorContinue { node, delta_time } => {
                self.selector_continue(node, delta_time)
            }
            Action::SelectorAfterChild { node, delta_time } => {
                self.selector_after_child(node, delta_time)
            }
            Action::ParallelVisit {
                node,
                delta_time,
                index,
            } => self.parallel_visit(node, delta_time, index),
            Action::ParallelAfterChild {
                node,
                delta_time,
                index,
            } => self.parallel_after_child(node, delta_time, index),
            Action::ParallelResolve { node } => self.parallel_resolve(node),
            Action::ParallelAbortUnfinished { node, index } => {
                self.parallel_abort_unfinished(node, index)
            }
            Action::ParallelFinish { node, status } => {
                self.node_mut(node).active = false;
                self.finish_status(node, status);
                None
            }
            Action::InvertAfterChild { node } => {
                let status = match self.take_status() {
                    LayerStatus::Success => LayerStatus::Failure,
                    LayerStatus::Failure => LayerStatus::Success,
                    LayerStatus::Running => LayerStatus::Running,
                };
                self.finish_status(node, status);
                None
            }
            Action::RepeatAfterChild { node } => self.repeat_after_child(node),
            Action::CooldownAfterChild { node } => self.cooldown_after_child(node),
            Action::TimeoutAfterChild { node } => self.timeout_after_child(node),
            Action::TimeoutAfterAbort { node } => {
                self.node_mut(node).active = false;
                self.finish_status(node, LayerStatus::Failure);
                None
            }
            Action::GuardAfterCondition { node, delta_time } => {
                self.guard_after_condition(node, delta_time)
            }
            Action::GuardAfterChild { node } => {
                let status = self.take_status();
                self.finish_status(node, status);
                None
            }
            Action::GuardAfterAbort { node } => {
                self.finish_status(node, LayerStatus::Failure);
                None
            }
            Action::ConditionAfter { node } => {
                let status = if self.take_bool() {
                    LayerStatus::Success
                } else {
                    LayerStatus::Failure
                };
                self.finish_status(node, status);
                None
            }
            Action::TaskAfter { node } => {
                let status = self.take_status();
                if status != LayerStatus::Running {
                    self.node_mut(node).active = false;
                }
                self.finish_status(node, status);
                None
            }
            Action::RunAfterCreate { node, delta_time } => {
                self.push(Action::RunAfterTick { node });
                Self::yielded(BtRequest::RunTick { node, delta_time }, Pending::RunTick)
            }
            Action::RunAfterTick { node } => self.run_after_tick(node),
            Action::RunAfterTerminalAbort { node, status } => {
                self.node_mut(node).active = false;
                self.finish_status(node, status);
                None
            }
            Action::ShouldAbort { node } => self.should_abort(node),
            Action::ShouldAbortChildren { node, index } => self.should_abort_children(node, index),
            Action::ShouldAbortAfterChild { node, index } => {
                if self.take_bool() {
                    self.put_bool(true);
                } else {
                    self.push(Action::ShouldAbortChildren {
                        node,
                        index: index + 1,
                    });
                }
                None
            }
            Action::ShouldAbortAfterGuard => {
                let value = self.take_bool();
                self.put_bool(value);
                None
            }
            Action::Abort { .. }
            | Action::AbortChildren { .. }
            | Action::AbortFinish { .. }
            | Action::RunFinishAbort { .. }
            | Action::ResetAll
            | Action::CompleteTick
            | Action::CompleteAbort
            | Action::CompleteReset => unreachable!("non-tick action reached tick dispatcher"),
        }
    }

    fn tick_node(&mut self, node: BtRuntimeNodeId, delta_time: f32) -> Option<Yielded> {
        match self.node(node).kind {
            BtNodeKind::Sequence => {
                if !self.node(node).active {
                    let runtime = self.node_mut(node);
                    runtime.cursor = 0;
                    runtime.active = true;
                }
                self.push(Action::SequenceContinue { node, delta_time });
                None
            }
            BtNodeKind::Selector => {
                if !self.node(node).active {
                    let runtime = self.node_mut(node);
                    runtime.cursor = 0;
                    runtime.active = true;
                    self.push(Action::SelectorContinue { node, delta_time });
                } else if self.node(node).cursor > 0 {
                    self.push(Action::SelectorPrecheck {
                        node,
                        delta_time,
                        candidate: 0,
                    });
                } else {
                    self.push(Action::SelectorContinue { node, delta_time });
                }
                None
            }
            BtNodeKind::Parallel => {
                if !self.node(node).active {
                    let runtime = self.node_mut(node);
                    runtime.done.fill(false);
                    runtime.active = true;
                }
                self.push(Action::ParallelVisit {
                    node,
                    delta_time,
                    index: 0,
                });
                None
            }
            BtNodeKind::Invert => {
                let child = self.child(node);
                self.push(Action::InvertAfterChild { node });
                self.push(Action::Tick {
                    node: child,
                    delta_time,
                });
                None
            }
            BtNodeKind::Repeat => {
                if !self.node(node).active {
                    let runtime = self.node_mut(node);
                    runtime.completed = 0;
                    runtime.active = true;
                }
                let child = self.child(node);
                self.push(Action::RepeatAfterChild { node });
                self.push(Action::Tick {
                    node: child,
                    delta_time,
                });
                None
            }
            BtNodeKind::Cooldown => self.tick_cooldown(node, delta_time),
            BtNodeKind::Timeout => self.tick_timeout(node, delta_time),
            BtNodeKind::Guard => {
                let leaf = self.node(node).leaf.expect("guard condition is missing");
                self.push(Action::GuardAfterCondition { node, delta_time });
                Self::yielded(
                    BtRequest::Condition {
                        leaf,
                        just_entered: false,
                    },
                    Pending::Condition,
                )
            }
            BtNodeKind::Wait => {
                let runtime = self.node_mut(node);
                if !runtime.active {
                    runtime.elapsed = 0.0;
                    runtime.active = true;
                }
                runtime.elapsed += delta_time;
                let status = if runtime.elapsed >= runtime.seconds {
                    runtime.active = false;
                    LayerStatus::Success
                } else {
                    LayerStatus::Running
                };
                self.finish_status(node, status);
                None
            }
            BtNodeKind::Task => {
                let runtime = self.node_mut(node);
                let just_entered = !runtime.active;
                runtime.active = true;
                let leaf = runtime.leaf.expect("task leaf is missing");
                self.push(Action::TaskAfter { node });
                Self::yielded(
                    BtRequest::Task {
                        node,
                        leaf,
                        just_entered,
                    },
                    Pending::Task,
                )
            }
            BtNodeKind::Condition => {
                let leaf = self.node(node).leaf.expect("condition leaf is missing");
                self.push(Action::ConditionAfter { node });
                Self::yielded(
                    BtRequest::Condition {
                        leaf,
                        just_entered: false,
                    },
                    Pending::Condition,
                )
            }
            BtNodeKind::Run => self.tick_run(node, delta_time),
        }
    }

    fn repeat_after_child(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        let status = self.take_status();
        if status == LayerStatus::Running {
            self.finish_status(node, LayerStatus::Running);
            return None;
        }

        let runtime = self.node_mut(node);
        runtime.completed = runtime.completed.wrapping_add(1);
        if runtime.repeat_count >= 0 && runtime.completed >= runtime.repeat_count {
            runtime.active = false;
            self.finish_status(node, LayerStatus::Success);
        } else {
            self.finish_status(node, LayerStatus::Running);
        }
        None
    }

    fn tick_cooldown(&mut self, node: BtRuntimeNodeId, delta_time: f32) -> Option<Yielded> {
        let blocked = {
            let runtime = self.node_mut(node);
            if runtime.primed {
                runtime.elapsed += delta_time;
                runtime.elapsed < runtime.seconds
            } else {
                false
            }
        };
        if blocked {
            self.finish_status(node, LayerStatus::Failure);
        } else {
            let child = self.child(node);
            self.push(Action::CooldownAfterChild { node });
            self.push(Action::Tick {
                node: child,
                delta_time,
            });
        }
        None
    }

    fn cooldown_after_child(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        let status = self.take_status();
        if status != LayerStatus::Running {
            let runtime = self.node_mut(node);
            runtime.primed = true;
            runtime.elapsed = 0.0;
        }
        self.finish_status(node, status);
        None
    }

    fn tick_timeout(&mut self, node: BtRuntimeNodeId, delta_time: f32) -> Option<Yielded> {
        let timed_out = {
            let runtime = self.node_mut(node);
            if !runtime.active {
                runtime.elapsed = 0.0;
                runtime.active = true;
            }
            runtime.elapsed += delta_time;
            runtime.elapsed > runtime.seconds
        };
        let child = self.child(node);
        if timed_out {
            self.push(Action::TimeoutAfterAbort { node });
            self.push(Action::Abort { node: child });
        } else {
            self.push(Action::TimeoutAfterChild { node });
            self.push(Action::Tick {
                node: child,
                delta_time,
            });
        }
        None
    }

    fn timeout_after_child(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        let status = self.take_status();
        if status != LayerStatus::Running {
            self.node_mut(node).active = false;
        }
        self.finish_status(node, status);
        None
    }

    fn guard_after_condition(&mut self, node: BtRuntimeNodeId, delta_time: f32) -> Option<Yielded> {
        if self.take_bool() {
            let child = self.child(node);
            self.push(Action::GuardAfterChild { node });
            self.push(Action::Tick {
                node: child,
                delta_time,
            });
        } else if matches!(
            self.node(node).abort_policy,
            AbortPolicy::SelfOnly | AbortPolicy::Both
        ) {
            let child = self.child(node);
            self.push(Action::GuardAfterAbort { node });
            self.push(Action::Abort { node: child });
        } else {
            self.finish_status(node, LayerStatus::Failure);
        }
        None
    }

    fn tick_run(&mut self, node: BtRuntimeNodeId, delta_time: f32) -> Option<Yielded> {
        if !self.node(node).active {
            self.node_mut(node).active = true;
            let region = self.node(node).region.expect("run region is missing");
            self.push(Action::RunAfterCreate { node, delta_time });
            Self::yielded(BtRequest::RunCreate { node, region }, Pending::RunCreate)
        } else {
            self.push(Action::RunAfterTick { node });
            Self::yielded(BtRequest::RunTick { node, delta_time }, Pending::RunTick)
        }
    }

    fn run_after_tick(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        let status = self.take_status();
        if status == LayerStatus::Running {
            self.finish_status(node, status);
            None
        } else {
            self.push(Action::RunAfterTerminalAbort { node, status });
            Self::yielded(BtRequest::RunAbort { node }, Pending::RunAbort)
        }
    }

    fn should_abort(&mut self, node: BtRuntimeNodeId) -> Option<Yielded> {
        match self.node(node).kind {
            BtNodeKind::Guard => {
                if matches!(
                    self.node(node).abort_policy,
                    AbortPolicy::LowerPriority | AbortPolicy::Both
                ) {
                    let leaf = self.node(node).leaf.expect("guard condition is missing");
                    self.push(Action::ShouldAbortAfterGuard);
                    Self::yielded(
                        BtRequest::Condition {
                            leaf,
                            just_entered: false,
                        },
                        Pending::Condition,
                    )
                } else {
                    self.put_bool(false);
                    None
                }
            }
            BtNodeKind::Sequence | BtNodeKind::Selector | BtNodeKind::Parallel => {
                self.push(Action::ShouldAbortChildren { node, index: 0 });
                None
            }
            BtNodeKind::Invert
            | BtNodeKind::Repeat
            | BtNodeKind::Cooldown
            | BtNodeKind::Timeout => {
                let child = self.child(node);
                self.push(Action::ShouldAbort { node: child });
                None
            }
            BtNodeKind::Wait | BtNodeKind::Task | BtNodeKind::Condition | BtNodeKind::Run => {
                self.put_bool(false);
                None
            }
        }
    }

    fn should_abort_children(&mut self, node: BtRuntimeNodeId, index: usize) -> Option<Yielded> {
        if index == self.node(node).children.len() {
            self.put_bool(false);
        } else {
            let child = self.node(node).children[index];
            self.push(Action::ShouldAbortAfterChild { node, index });
            self.push(Action::ShouldAbort { node: child });
        }
        None
    }

    fn child(&self, node: BtRuntimeNodeId) -> BtRuntimeNodeId {
        self.node(node).children[0]
    }
}
