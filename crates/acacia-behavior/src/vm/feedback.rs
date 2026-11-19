use super::runtime::{ExternalPending, Operation, TopOperation};
use super::{
    BehaviorOutcome, BehaviorVm, ExecutionId, FeedbackRejected, VmError, VmFeedback, VmYield,
};

/// How many outcomes one execution holds between evaluations before it refuses more.
pub const FEEDBACK_CAPACITY: usize = 64;

impl BehaviorVm {
    /// Outcomes that were accepted but whose activation ended before they could be delivered.
    pub fn dropped_feedback(&self) -> u32 {
        self.dropped_feedback
    }

    /// Queues an outcome for the start of a later evaluation. This never runs the graph, so it is
    /// safe while a tick is suspended on a leaf or on another outcome.
    pub fn post_feedback(
        &mut self,
        execution: ExecutionId,
        outcome: BehaviorOutcome,
    ) -> Result<(), FeedbackRejected> {
        if !self.arena.holds_execution(execution) {
            return Err(FeedbackRejected::Stale);
        }
        if self.feedback.len() >= FEEDBACK_CAPACITY {
            return Err(FeedbackRejected::Full);
        }
        self.feedback.push_back(VmFeedback { execution, outcome });
        Ok(())
    }

    /// Delivers what was queued before this evaluation, then evaluates. Anything posted from here
    /// on waits for the next one, so delivery cannot chase its own feedback.
    pub(super) fn begin_evaluation(&mut self, delta_time: f32) -> Result<VmYield, VmError> {
        self.clock.evaluation_delta = delta_time;
        let remaining = self.feedback.len();
        self.deliver_feedback(delta_time, remaining)
    }

    pub(super) fn continue_feedback(&mut self) -> Result<VmYield, VmError> {
        let Some(Operation {
            top:
                TopOperation::Feedback {
                    delta_time,
                    remaining,
                },
            ..
        }) = self.operation.take()
        else {
            return Err(VmError::RuntimeInvariant(
                "feedback delivery lost its operation",
            ));
        };
        self.pending = None;
        self.deliver_feedback(delta_time, remaining)
    }

    fn deliver_feedback(
        &mut self,
        delta_time: f32,
        mut remaining: usize,
    ) -> Result<VmYield, VmError> {
        while remaining > 0 {
            remaining -= 1;
            let Some(entry) = self.feedback.pop_front() else {
                break;
            };
            if self.arena.holds_execution(entry.execution) {
                self.operation = Some(Operation {
                    current: self.arena.root(),
                    continuations: Vec::new(),
                    top: TopOperation::Feedback {
                        delta_time,
                        remaining,
                    },
                });
                self.pending = Some(ExternalPending::Feedback);
                return Ok(VmYield::Feedback(entry));
            }
            self.dropped_feedback = self.dropped_feedback.saturating_add(1);
        }
        self.begin_root_tick(delta_time)
    }
}
