use super::AudioState;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_spatial::ListenerSelectionInternal;
use acacia_audio_spatial::{
    spatial::listeners::AudioListener, spatial::listeners::AudioListenerSelection, spatial::listeners::ListenerSet,
    spatial::listeners::ListenerZoneFilter,
};

impl AudioState {
    /// The last accepted listener configuration. Changes reach the mixer at
    /// the next command boundary; a full queue leaves this snapshot unchanged.
    pub fn listeners(&self) -> ListenerSet {
        self.concurrency.lock().listeners
    }

    pub fn listener(&self, index: usize) -> Result<Option<AudioListener>, AudioError> {
        validate_index(index)?;
        Ok(self.listeners().get(index).copied())
    }

    /// Set one stable listener slot, or remove it with `None`.
    pub fn set_listener(&self, index: usize, listener: Option<AudioListener>) -> Result<(), AudioError> {
        validate_index(index)?;
        if let Some(listener) = listener {
            listener.validate()?;
        }
        self.try_send(AudioCommand::SetListener { index, listener })
            .map_err(|_| AudioError::CommandQueueFull)
    }

    pub fn get_listener_zone_filter(&self, index: usize) -> Result<ListenerZoneFilter, AudioError> {
        validate_index(index)?;
        Ok(self.listeners().zone_filter(index))
    }

    /// Update a listener slot's zone dimension and layer filter atomically via the command queue.
    pub fn set_listener_zone_filter(&self, index: usize, filter: ListenerZoneFilter) -> Result<(), AudioError> {
        validate_index(index)?;
        if self.listeners().zone_filter(index) == filter {
            return Ok(());
        }
        self.try_send(AudioCommand::SetListenerZoneFilter { index, filter })
            .map_err(|_| AudioError::CommandQueueFull)
    }

    pub fn voice_listeners(&self, voice: AudioVoiceId) -> Result<AudioListenerSelection, AudioError> {
        if self.voice_state(voice) == acacia_audio_voice::voice::source::AudioPlaybackState::Invalid {
            return Err(AudioError::NoVoiceSlot);
        }
        Ok(AudioListenerSelection::from_bits(
            self.tracked(voice)?
                .listeners
                .load(std::sync::atomic::Ordering::Acquire),
        ))
    }

    pub fn set_voice_listeners(
        &self,
        voice_id: AudioVoiceId,
        selection: AudioListenerSelection,
    ) -> Result<(), AudioError> {
        self.voice_listeners(voice_id)?;
        self.try_send(AudioCommand::SetVoiceListeners { voice_id, selection })
            .map_err(|_| AudioError::CommandQueueFull)
    }
}

pub(super) fn validate_index(index: usize) -> Result<(), AudioError> {
    if index >= acacia_audio_spatial::spatial::listeners::MAX_LISTENERS {
        return Err(AudioError::InvalidParameter {
            name: "listener",
            reason: "listener index must be in 0..8",
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/state/listeners.rs"]
pub(crate) mod tests;
