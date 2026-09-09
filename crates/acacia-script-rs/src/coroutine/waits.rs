use core::task::Poll;

use crate::ScriptCtx;

use super::pump::{CoroutinePhase, CoroutineTick};
use super::slot::WorldRequest;
use super::CoroutineContext;

impl CoroutineContext {
    /// Wait for active, scaled Update time. Even zero seconds crosses a frame boundary.
    pub fn seconds(&self, seconds: f32) -> WorldRequest<()> {
        assert!(
            seconds.is_finite() && seconds >= 0.0,
            "coroutine duration must be finite and non-negative"
        );
        let mut remaining = f64::from(seconds);
        let mut last_frame = None;
        self.slot.poll_request(move |context, tick| {
            let Some(previous) = last_frame else {
                last_frame = Some(tick.frame);
                return Poll::Pending;
            };
            if tick.phase != CoroutinePhase::Update || tick.frame == previous {
                return Poll::Pending;
            }
            last_frame = Some(tick.frame);
            let delta = context.delta_time();
            assert!(
                delta.is_finite() && delta >= 0.0,
                "coroutine clock delta must be finite and non-negative"
            );
            remaining -= f64::from(delta);
            if remaining <= 0.0 {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    pub fn next_frame(&self) -> WorldRequest<()> {
        self.wait_for_phase(CoroutinePhase::Update)
    }

    pub fn next_fixed_update(&self) -> WorldRequest<()> {
        self.wait_for_phase(CoroutinePhase::FixedUpdate)
    }

    pub fn end_of_frame(&self) -> WorldRequest<()> {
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

    fn wait_for_phase(&self, phase: CoroutinePhase) -> WorldRequest<()> {
        let mut start: Option<CoroutineTick> = None;
        self.slot.poll_request(move |_, tick| {
            let Some(first) = start else {
                start = Some(tick);
                return Poll::Pending;
            };
            let later = if phase == CoroutinePhase::Update {
                tick.frame > first.frame
            } else {
                tick.ordinal > first.ordinal
            };
            if tick.phase == phase && later {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/waits.rs"]
mod tests;
