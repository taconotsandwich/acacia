use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioState;
use acacia_audio_device::state::play::transition::AudioStateInternal as _;
use acacia_audio_mixer::event::transition_status::TransitionPhase;

impl AudioEvents {
    /// Request cancellation of a pending transition or seek. True queues an
    /// attempt for the next event update; the renderer can still commit its fade
    /// first. Inspect transition_status for the outcome. False means there is no
    /// cancellable request. Cancellation keeps the original source playing.
    pub fn cancel_transition(&mut self, id: AudioEventId) -> Result<bool, AudioError> {
        let instance = self.instance_mut(id)?;
        if let Some(child) = instance.nested.children.current {
            return self.cancel_transition(child);
        }
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            return Ok(false);
        }
        let Some(request) = &mut instance.transition else {
            return Ok(false);
        };
        if request
            .event
            .as_ref()
            .is_some_and(super::music::EventJump::stop_sent)
        {
            return Ok(false);
        }
        if request.progress.as_ref().is_some_and(|progress| {
            !matches!(
                progress.read().0,
                TransitionPhase::Preparing
                    | TransitionPhase::WaitingForData
                    | TransitionPhase::Scheduled
            )
        }) {
            return Ok(false);
        }
        request.cancel_requested = true;
        Ok(true)
    }

    /// Returns true when a queued predecessor must install before cancellation
    /// can arbitrate with its renderer. Defer preparing another replacement then.
    pub(super) fn apply_transition_cancellation(
        instance: &mut EventInstance,
        audio: &mut AudioState,
    ) -> bool {
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            return false;
        }
        let Some(request) = instance
            .transition
            .as_mut()
            .filter(|request| request.cancel_requested)
        else {
            return false;
        };
        let superseding = request.previous.is_some();
        let prepared = if request.progress.is_some() {
            &mut *request
        } else if let Some(previous) = &mut request.previous {
            &mut ***previous
        } else {
            &mut *request
        };
        if prepared.previous.is_some() {
            return true;
        }
        if let Some(progress) = &prepared.progress {
            // Cancelling an unprepared replacement must not undo a predecessor
            // whose fade has already committed. Keep it until its timeline has
            // caught up with the output clock.
            if request_is_committed(progress) && request.progress.is_none() {
                let at = request.planned_destination(audio.clock_handle().sample_rate());
                let previous = request
                    .previous
                    .take()
                    .map(|mut previous| previous.value.take().expect("retained predecessor"));
                if let Some(observation) = &mut instance.last_transition {
                    observation.status.phase = TransitionPhase::Cancelled;
                    observation.status.start_sample = at;
                }
                instance.transition = previous;
                instance.seek = None;
                return false;
            }
            let prepared = if request.progress.is_some() {
                &mut *request
            } else {
                request.previous.as_mut().expect("prepared predecessor")
            };
            let progress = prepared.progress.as_ref().expect("prepared progress");
            if progress.read().0 == TransitionPhase::Preparing && superseding {
                return true;
            }
            let old = prepared.old.iter().map(|voice| voice.id);
            let replacements = instance
                .voices
                .iter()
                .chain(prepared.instrument_voice.iter())
                .map(|voice| voice.id);
            match audio.cancel_event_group(old, replacements, progress) {
                Ok(true) => {}
                Ok(false) => {
                    request.cancel_requested = false;
                    return false;
                }
                Err(_) => return true,
            }
            instance.voices = std::mem::take(&mut prepared.old);
        }
        if let Some(observation) = &mut instance.last_transition {
            observation.status.phase = TransitionPhase::Cancelled;
            observation.status.start_sample =
                request.planned_destination(audio.clock_handle().sample_rate());
        }
        instance.transition = None;
        instance.seek = None;
        false
    }
}

fn request_is_committed(
    progress: &acacia_audio_mixer::event::transition_status::TransitionProgress,
) -> bool {
    matches!(
        progress.read().0,
        TransitionPhase::Fading | TransitionPhase::Started
    )
}

/// A crossfade needs actual source ownership before reserving additional voices.
/// Cancel an uncommitted predecessor first; a committed jump must reach the
/// output clock before a later authored transition can replace its destination.
pub(super) fn cancel_predecessor(
    instance: &mut EventInstance,
    audio: &mut AudioState,
) -> Result<bool, AudioError> {
    let request = instance.transition.as_mut().expect("pending transition");
    let Some(previous) = &mut request.previous else {
        return Ok(true);
    };
    if previous.previous.is_some() {
        return Ok(false);
    }
    let progress = previous.progress.as_ref().expect("prepared predecessor");
    let old = previous.old.iter().map(|voice| voice.id);
    let replacements = instance
        .voices
        .iter()
        .chain(previous.instrument_voice.iter())
        .map(|voice| voice.id);
    if !audio.cancel_event_group(old, replacements, progress)? {
        return Ok(false);
    }
    instance.voices = std::mem::take(&mut previous.old);
    request.previous = None;
    Ok(true)
}
