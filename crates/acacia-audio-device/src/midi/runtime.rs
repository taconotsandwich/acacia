use crate::AudioState;
use crate::state::AudioStateInternal as _;
use crate::state::command_sink::AudioStateInternal as _;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_clock::{DspClock, ScheduledTime};
use acacia_audio_core::AudioError;

use std::sync::Arc;
test_access! {

#[derive(Clone)]
pub(super) struct Runtime {
    pub clock: Arc<DspClock>,
    generation: u64,
    control: Option<(acacia_audio_io::runtime_control::AudioRuntimeControl, u64)>,
}
}

impl Runtime {
    pub fn new(audio: &AudioState) -> Result<Self, AudioError> {
        let value = Self {
            clock: audio.clock_handle(),
            generation: audio.schedule_generation(),
            control: audio.runtime_lifecycle(),
        };
        value.require_active()?;
        Ok(value)
    }

    pub fn active(&self) -> bool {
        self.control
            .as_ref()
            .is_none_or(|(control, generation)| control.current_generation() == *generation)
    }

    pub fn require_active(&self) -> Result<(), AudioError> {
        if self.active() {
            Ok(())
        } else {
            Err(super::invalid("audio runtime has been retired"))
        }
    }

    pub fn validate_time(&self, at: &ScheduledTime) -> Result<(), AudioError> {
        self.require_active()?;
        at.validate_clock(&self.clock, self.generation)
    }
}
