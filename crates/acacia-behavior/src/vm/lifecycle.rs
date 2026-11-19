use crate::{ExecutionPhase, ExitCause};

use super::runtime::{ExternalPending, TopOperation};
use super::{BehaviorVm, LeafResult, TaskExit, VmError, VmYield};

impl BehaviorVm {
    pub fn phase(&self) -> ExecutionPhase {
        self.phase
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self) -> Result<(), VmError> {
        self.require_idle()?;
        self.paused = true;
        Ok(())
    }

    pub fn resume(&mut self) -> Result<(), VmError> {
        self.require_idle()?;
        self.paused = false;
        Ok(())
    }

    pub fn begin_stop(&mut self, cause: ExitCause) -> Result<VmYield, VmError> {
        self.require_idle()?;
        if !matches!(cause, ExitCause::Cancelled | ExitCause::Disabled) {
            return Err(VmError::InvalidStopCause(cause));
        }
        if self.phase != ExecutionPhase::Active {
            return Ok(VmYield::Complete(self.status()));
        }
        self.begin_teardown(TopOperation::Stop(cause))
    }

    /// Abandons the suspended operation. A tick or forced change keeps its activations for a
    /// later tick. Teardown cannot be left half done, so its remaining steps run here without
    /// managed code and their notifications are dropped.
    pub fn cancel_operation(&mut self) -> Result<(), VmError> {
        let mut dropped = Vec::new();
        self.abandon_operation(&mut dropped)
    }

    /// Ends the execution without running any managed code and returns the exit of every task
    /// that was still active. Exit actions are skipped because the owner is gone.
    pub fn release_owner(&mut self) -> Vec<TaskExit> {
        let mut exits = Vec::new();
        let released = self.release_into(&mut exits);
        debug_assert_eq!(released, Ok(()));
        exits
    }

    fn release_into(&mut self, exits: &mut Vec<TaskExit>) -> Result<(), VmError> {
        if self.operation.is_some() {
            self.abandon_operation(exits)?;
        }
        if self.phase == ExecutionPhase::Active {
            let first = self.begin_teardown(TopOperation::Release)?;
            collect_exit(first, exits);
            self.drain_teardown(exits)?;
        }
        Ok(())
    }

    fn abandon_operation(&mut self, exits: &mut Vec<TaskExit>) -> Result<(), VmError> {
        let operation = self.operation.as_ref().ok_or(VmError::NoOperation)?;
        if operation.top.is_teardown() {
            self.drain_teardown(exits)
        } else {
            self.cancel_suspended()
        }
    }

    fn drain_teardown(&mut self, exits: &mut Vec<TaskExit>) -> Result<(), VmError> {
        while let Some(operation) = &self.operation {
            if !operation.top.is_teardown() {
                return self.cancel_suspended();
            }
            let yielded = self.answer_pending()?;
            collect_exit(yielded, exits);
        }
        Ok(())
    }

    fn answer_pending(&mut self) -> Result<VmYield, VmError> {
        match self.pending {
            Some(ExternalPending::FsmAction(_)) => self.submit(LeafResult::Action),
            Some(
                ExternalPending::FsmStateChange(_)
                | ExternalPending::BtLeafAbort(_)
                | ExternalPending::BtTaskExit { .. },
            ) => self.continue_event(),
            _ => Err(VmError::RuntimeInvariant(
                "execution teardown is waiting for a leaf result",
            )),
        }
    }
}

fn collect_exit(yielded: VmYield, exits: &mut Vec<TaskExit>) {
    if let VmYield::TaskExited(exit) = yielded {
        exits.push(exit);
    }
}
