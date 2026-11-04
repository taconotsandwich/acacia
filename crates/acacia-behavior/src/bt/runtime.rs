use crate::{BtNode, LayerStatus};

use super::state::{Action, Operation, Pending, RuntimeNode, Value, Yielded, flatten};
use super::{BtCompletion, BtNodeSnapshot, BtRequest, BtResponse, BtRuntimeError, BtRuntimeNodeId};

#[derive(Clone, Debug)]
pub(crate) struct BtRegionRuntime {
    pub(super) nodes: Vec<RuntimeNode>,
    pub(super) operation: Option<Operation>,
}

impl BtRegionRuntime {
    pub(crate) fn new(root: &BtNode) -> Self {
        Self {
            nodes: flatten(root),
            operation: None,
        }
    }

    pub(crate) fn begin_tick(&mut self, delta_time: f32) -> Result<BtRequest, BtRuntimeError> {
        if !delta_time.is_finite() || delta_time < 0.0 {
            return Err(BtRuntimeError::InvalidDeltaTime);
        }
        if self.operation.is_some() {
            return Err(BtRuntimeError::Busy);
        }

        self.operation = Some(Operation::new(vec![
            Action::CompleteTick,
            Action::Tick {
                node: self.root(),
                delta_time,
            },
        ]));
        Ok(self.drive())
    }

    pub(crate) fn begin_abort(&mut self) -> BtRequest {
        self.operation = Some(Operation::new(vec![
            Action::CompleteAbort,
            Action::Abort { node: self.root() },
        ]));
        self.drive()
    }

    pub(crate) fn begin_reset(&mut self) -> BtRequest {
        self.operation = Some(Operation::new(vec![
            Action::CompleteReset,
            Action::ResetAll,
            Action::Abort { node: self.root() },
        ]));
        self.drive()
    }

    pub(crate) fn resume(&mut self, response: BtResponse) -> Result<BtRequest, BtRuntimeError> {
        let pending = self
            .operation
            .as_ref()
            .and_then(|operation| operation.pending)
            .ok_or(BtRuntimeError::NotWaiting)?;

        let value = match (pending, response) {
            (Pending::Condition, BtResponse::Condition(value)) => Some(Value::Bool(value)),
            (Pending::Task, BtResponse::Task(status)) => Some(Value::Status(status)),
            (Pending::RunCreate, BtResponse::RunCreated)
            | (Pending::RunAbort, BtResponse::RunAborted)
            | (Pending::LeafAbort, BtResponse::LeafAbortDelivered) => None,
            (Pending::RunTick, BtResponse::RunStatus(status)) => Some(Value::Status(status)),
            _ => return Err(BtRuntimeError::UnexpectedResponse),
        };

        let operation = self
            .operation
            .as_mut()
            .expect("pending operation disappeared");
        operation.pending = None;
        operation.value = value;
        Ok(self.drive())
    }

    pub(crate) fn cancel_operation(&mut self) -> Result<(), BtRuntimeError> {
        if self.operation.take().is_none() {
            return Err(BtRuntimeError::NoOperation);
        }
        Ok(())
    }

    pub(crate) fn node_leaf(&self, node: BtRuntimeNodeId) -> Option<crate::LeafId> {
        self.nodes[node.index()].leaf
    }

    pub(crate) fn node_path(&self, node: BtRuntimeNodeId) -> &str {
        &self.nodes[node.index()].path
    }

    pub(crate) fn snapshot(&self) -> Vec<BtNodeSnapshot> {
        self.nodes
            .iter()
            .map(|node| BtNodeSnapshot {
                path: node.path.clone(),
                kind: node.kind,
                status: node.last_status,
            })
            .collect()
    }

    fn drive(&mut self) -> BtRequest {
        loop {
            let action = self
                .operation
                .as_mut()
                .expect("behavior-tree operation disappeared")
                .actions
                .pop()
                .expect("behavior-tree operation exhausted without completion");

            let yielded = match action {
                Action::Abort { .. }
                | Action::AbortChildren { .. }
                | Action::AbortFinish { .. }
                | Action::RunFinishAbort { .. } => self.drive_teardown_action(action),
                Action::ResetAll => {
                    for node in &mut self.nodes {
                        node.reset();
                    }
                    None
                }
                Action::CompleteTick => {
                    let status = self.take_status();
                    self.operation = None;
                    return BtRequest::Complete(BtCompletion::Tick(status));
                }
                Action::CompleteAbort => {
                    self.operation = None;
                    return BtRequest::Complete(BtCompletion::Abort);
                }
                Action::CompleteReset => {
                    self.operation = None;
                    return BtRequest::Complete(BtCompletion::Reset);
                }
                _ => self.drive_tick_action(action),
            };

            if let Some((request, pending)) = yielded {
                self.operation
                    .as_mut()
                    .expect("behavior-tree operation disappeared")
                    .pending = Some(pending);
                return request;
            }
        }
    }

    pub(super) fn root(&self) -> BtRuntimeNodeId {
        BtRuntimeNodeId::from_index(0)
    }

    pub(super) fn node(&self, id: BtRuntimeNodeId) -> &RuntimeNode {
        &self.nodes[id.index()]
    }

    pub(super) fn node_mut(&mut self, id: BtRuntimeNodeId) -> &mut RuntimeNode {
        &mut self.nodes[id.index()]
    }

    pub(super) fn push(&mut self, action: Action) {
        self.operation
            .as_mut()
            .expect("behavior-tree operation disappeared")
            .actions
            .push(action);
    }

    pub(super) fn finish_status(&mut self, node: BtRuntimeNodeId, status: LayerStatus) {
        self.node_mut(node).last_status = status;
        self.put_value(Value::Status(status));
    }

    pub(super) fn put_bool(&mut self, value: bool) {
        self.put_value(Value::Bool(value));
    }

    pub(super) fn take_status(&mut self) -> LayerStatus {
        let value = self.take_value();
        let Value::Status(status) = value else {
            panic!("behavior-tree continuation expected a status");
        };
        status
    }

    pub(super) fn take_bool(&mut self) -> bool {
        let value = self.take_value();
        let Value::Bool(value) = value else {
            panic!("behavior-tree continuation expected a boolean");
        };
        value
    }

    fn put_value(&mut self, value: Value) {
        let slot = &mut self
            .operation
            .as_mut()
            .expect("behavior-tree operation disappeared")
            .value;
        assert!(
            slot.is_none(),
            "behavior-tree continuation value was not consumed"
        );
        *slot = Some(value);
    }

    fn take_value(&mut self) -> Value {
        self.operation
            .as_mut()
            .expect("behavior-tree operation disappeared")
            .value
            .take()
            .expect("behavior-tree continuation value is missing")
    }

    pub(super) fn yielded(request: BtRequest, pending: Pending) -> Option<Yielded> {
        Some((request, pending))
    }
}
