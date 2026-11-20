use super::{AudioEventId, AudioEvents};
use acacia_audio_core::AudioError;
pub(crate) use acacia_audio_mixer::event::transition_status::{
    TransitionObservation, TransitionProgress,
};
pub use acacia_audio_mixer::event::transition_status::{TransitionPhase, TransitionStatus};
impl AudioEvents {
    /// Latest accepted transition or live seek, retained until restart or a new
    /// request. Renderer progress may lead the audible output clock. Nested
    /// parents expose their child's status, including its final outcome.
    pub fn transition_status(
        &self,
        id: AudioEventId,
    ) -> Result<Option<TransitionStatus>, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| AudioError::InvalidEvent("unknown or released event".into()))?;
        if let Some(child) = instance.nested.children.current {
            return self.transition_status(child);
        }
        let mut status = instance
            .last_transition
            .as_ref()
            .map(TransitionObservation::read);
        if let (Some(status), Some(request)) = (&mut status, &instance.transition) {
            status.cancellation_requested = request.cancel_requested;
            if request.start.is_none() {
                status.start_sample =
                    request.planned_destination(self.concurrency.lock().clock.sample_rate());
            }
        }
        Ok(status)
    }
}
