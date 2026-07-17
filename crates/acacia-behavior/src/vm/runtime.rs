use super::{LeafResult, VmError, VmYield};
use crate::LayerStatus;

#[derive(Clone, Debug, Default)]
pub struct BehaviorVm {
    state: VmState,
}

#[derive(Clone, Debug, Default)]
enum VmState {
    #[default]
    Dormant,
    #[cfg(test)]
    ProbeCondition {
        leaf: u32,
        waiting: bool,
        result: Option<bool>,
    },
}

impl BehaviorVm {
    #[cfg(test)]
    pub(crate) fn dormant() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn probe_condition(leaf: u32) -> Self {
        Self {
            state: VmState::ProbeCondition {
                leaf,
                waiting: false,
                result: None,
            },
        }
    }

    pub fn step(&mut self) -> Result<VmYield, VmError> {
        match &mut self.state {
            VmState::Dormant => Ok(VmYield::Complete(LayerStatus::Running)),
            #[cfg(test)]
            VmState::ProbeCondition {
                leaf,
                waiting,
                result,
            } => {
                if *waiting {
                    return Err(VmError::WaitingForLeaf);
                }
                if let Some(value) = result.take() {
                    return Ok(VmYield::Complete(if value {
                        LayerStatus::Success
                    } else {
                        LayerStatus::Failure
                    }));
                }
                *waiting = true;
                Ok(VmYield::Leaf(super::LeafRequest {
                    index: *leaf,
                    kind: crate::LeafKind::Condition,
                    just_entered: true,
                }))
            }
        }
    }

    pub fn submit(&mut self, _value: LeafResult) -> Result<(), VmError> {
        match &mut self.state {
            VmState::Dormant => Err(VmError::NotWaitingForLeaf),
            #[cfg(test)]
            VmState::ProbeCondition {
                waiting, result, ..
            } => {
                if !*waiting {
                    return Err(VmError::NotWaitingForLeaf);
                }
                let LeafResult::Condition(value) = _value else {
                    return Err(VmError::WrongLeafResultKind);
                };
                *waiting = false;
                *result = Some(value);
                Ok(())
            }
        }
    }
}
