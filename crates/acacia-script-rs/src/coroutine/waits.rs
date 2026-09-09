use core::task::Poll;

use crate::ScriptCtx;

use super::pump::CoroutinePhase;
use super::slot::WorldRequest;
use super::{CoroutineContext, WaitCondition, WaitRequest};

impl CoroutineContext {
    /// Wait for active, scaled Update time. Even zero seconds crosses a frame boundary.
    pub fn seconds(&self, seconds: f32) -> WaitRequest {
        assert!(
            seconds.is_finite() && seconds >= 0.0,
            "coroutine duration must be finite and non-negative"
        );
        WaitRequest::new(
            self.slot.schedule.clone(),
            WaitCondition::Seconds(f64::from(seconds)),
        )
    }

    pub fn next_frame(&self) -> WaitRequest {
        self.wait_for_phase(CoroutinePhase::Update)
    }

    pub fn next_fixed_update(&self) -> WaitRequest {
        self.wait_for_phase(CoroutinePhase::FixedUpdate)
    }

    pub fn end_of_frame(&self) -> WaitRequest {
        self.wait_for_phase(CoroutinePhase::EndOfFrame)
    }

    /// Evaluate once per Update frame, while the owning script is enabled and active.
    pub fn until(
        &self,
        mut predicate: impl FnMut(&mut ScriptCtx<'_>) -> bool + Send + 'static,
    ) -> WorldRequest<()> {
        let mut last_frame = None;
        self.slot.poll_request(move |context, tick| {
            if tick.phase != CoroutinePhase::Update || last_frame == Some(tick.frame) {
                return Poll::Pending;
            }
            last_frame = Some(tick.frame);
            if predicate(context) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    pub fn while_(
        &self,
        mut predicate: impl FnMut(&mut ScriptCtx<'_>) -> bool + Send + 'static,
    ) -> WorldRequest<()> {
        self.until(move |context| !predicate(context))
    }

    fn wait_for_phase(&self, phase: CoroutinePhase) -> WaitRequest {
        WaitRequest::new(self.slot.schedule.clone(), WaitCondition::Phase(phase))
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/waits.rs"]
mod tests;
