use std::sync::{Arc, atomic::Ordering};

use super::{controls::GraphControl, replacement::ReplacementStatus};
use crate::{AudioError, GraphReplacementState, GraphValue};

pub(crate) struct VoiceGraphControl {
    active: GraphControl,
    pending: Option<GraphControl>,
    status: Option<Arc<ReplacementStatus>>,
    pub(crate) channels: usize,
}

impl VoiceGraphControl {
    fn selected(&self) -> &GraphControl {
        self.pending
            .as_ref()
            .filter(|_| self.state() != GraphReplacementState::Rejected)
            .unwrap_or(&self.active)
    }

    pub(crate) fn inspection(&self) -> (u64, &[crate::GraphInterfacePin]) {
        let selected = self.selected();
        (selected.id, selected.inputs())
    }

    pub(crate) fn new(active: GraphControl, channels: usize) -> Self {
        Self {
            active,
            channels,
            pending: None,
            status: None,
        }
    }

    pub(crate) fn state(&self) -> GraphReplacementState {
        self.status
            .as_ref()
            .map_or(GraphReplacementState::Idle, |status| {
                GraphReplacementState::read(status.value.load(Ordering::Acquire))
            })
    }

    fn resolve(&mut self) {
        match self.state() {
            GraphReplacementState::Complete => {
                if let Some(control) = self.pending.take() {
                    self.active = control;
                }
            }
            GraphReplacementState::Rejected => {
                self.pending = None;
            }
            _ => {}
        }
    }

    pub(crate) fn can_replace(&mut self, identity: Option<u64>) -> Result<(), AudioError> {
        self.resolve();
        if self.pending.is_some() {
            return Err(AudioError::InvalidParameter {
                name: "graph replacement",
                reason: "the previous replacement is still pending or draining",
            });
        }
        if identity.is_some_and(|id| id != self.active.id) {
            return Err(AudioError::InvalidParameter {
                name: "live update graph",
                reason: "graph was replaced; inspect its identity again",
            });
        }
        Ok(())
    }

    pub(crate) fn accept(&mut self, control: GraphControl, status: Arc<ReplacementStatus>) {
        self.pending = Some(control);
        self.status = Some(status);
    }

    pub(crate) fn send(
        &mut self,
        identity: Option<u64>,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError> {
        self.resolve();
        let target = self.pending.as_mut().unwrap_or(&mut self.active);
        if identity.is_some_and(|id| id != target.id) {
            return Err(AudioError::InvalidParameter {
                name: "live update graph",
                reason: "graph was replaced; inspect its identity again",
            });
        }
        target.send(name, value, at)
    }
}
