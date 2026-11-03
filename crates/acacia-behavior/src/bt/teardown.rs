use crate::BtNodeKind;

use super::BtRequest;
use super::runtime::BtRegionRuntime;
use super::state::{Action, Pending, Yielded};

impl BtRegionRuntime {
    pub(super) fn drive_teardown_action(&mut self, action: Action) -> Option<Yielded> {
        match action {
            Action::Abort { node } => match self.node(node).kind {
                BtNodeKind::Sequence | BtNodeKind::Selector | BtNodeKind::Parallel => {
                    self.push(Action::AbortFinish { node });
                    self.push(Action::AbortChildren { node, index: 0 });
                    None
                }
                BtNodeKind::Invert
                | BtNodeKind::Repeat
                | BtNodeKind::Cooldown
                | BtNodeKind::Timeout
                | BtNodeKind::Guard => {
                    let child = self.node(node).children[0];
                    self.push(Action::AbortFinish { node });
                    self.push(Action::Abort { node: child });
                    None
                }
                BtNodeKind::Wait => {
                    let runtime = self.node_mut(node);
                    runtime.active = false;
                    runtime.elapsed = 0.0;
                    None
                }
                BtNodeKind::Task => {
                    if self.node(node).active {
                        let leaf = self.node(node).leaf.expect("task leaf is missing");
                        self.node_mut(node).active = false;
                        Self::yielded(BtRequest::LeafAbort { node, leaf }, Pending::LeafAbort)
                    } else {
                        None
                    }
                }
                BtNodeKind::Condition => {
                    self.node_mut(node).active = false;
                    None
                }
                BtNodeKind::Run => {
                    if self.node(node).active {
                        self.push(Action::RunFinishAbort { node });
                        Self::yielded(BtRequest::RunAbort { node }, Pending::RunAbort)
                    } else {
                        None
                    }
                }
            },
            Action::AbortChildren { node, index } => {
                if index < self.node(node).children.len() {
                    let child = self.node(node).children[index];
                    self.push(Action::AbortChildren {
                        node,
                        index: index + 1,
                    });
                    self.push(Action::Abort { node: child });
                }
                None
            }
            Action::AbortFinish { node } => {
                let runtime = self.node_mut(node);
                runtime.active = false;
                if runtime.kind == BtNodeKind::Cooldown {
                    runtime.primed = false;
                    runtime.elapsed = 0.0;
                }
                None
            }
            Action::RunFinishAbort { node } => {
                self.node_mut(node).active = false;
                None
            }
            _ => unreachable!("non-teardown action reached teardown dispatcher"),
        }
    }
}
