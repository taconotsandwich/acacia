use super::AudioState;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;
use acacia_audio_voice::voice::time_stretch::TimeStretchOptionsInternal;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;

impl AudioState {
    pub(super) fn prepare_transposition(
        &self,
        voice: AudioVoiceId,
    ) -> Result<Option<Box<PreparedTimeStretch>>, AudioError> {
        let tracked = self.tracked(voice)?;
        let (rate, channels) = require_format(tracked)?;
        (!tracked.time_stretch_prepared)
            .then(|| PreparedTimeStretch::new(tracked.time_stretch, usize::from(channels), rate, &self.memory()))
            .transpose()
    }

    pub fn set_tempo(&mut self, voice: AudioVoiceId, tempo: f32) -> Result<(), AudioError> {
        self.set_time_stretch(
            voice,
            AudioTimeStretchOptions {
                tempo,
                ..self.time_stretch(voice)?
            },
        )
    }

    pub fn set_transpose_semitones(&mut self, voice: AudioVoiceId, transpose_semitones: f32) -> Result<(), AudioError> {
        self.set_time_stretch(
            voice,
            AudioTimeStretchOptions {
                transpose_semitones,
                ..self.time_stretch(voice)?
            },
        )
    }

    /// Maximum native source frames read ahead of audible playback, including
    /// pitch and device-rate filtering. This is an input requirement, not an
    /// added delay for buffered clips whose PCM is already available.
    pub fn time_stretch_lookahead_frames(&self, voice: AudioVoiceId) -> Result<u32, AudioError> {
        let tracked = self.tracked(voice)?;
        Ok(if tracked.time_stretch_prepared {
            acacia_audio_voice::engine::max_lookahead_frames(tracked.time_stretch.quality)
        } else {
            0
        })
    }

    pub fn time_stretch(&self, voice: AudioVoiceId) -> Result<AudioTimeStretchOptions, AudioError> {
        Ok(self.tracked(voice)?.time_stretch)
    }

    /// Update independent tempo and transposition. Processor storage is
    /// prepared on this thread when enabling processing. The quality window
    /// is fixed while processing is active; rate changes retain the analysis.
    pub fn set_time_stretch(
        &mut self,
        voice_id: AudioVoiceId,
        options: AudioTimeStretchOptions,
    ) -> Result<(), AudioError> {
        options.validate()?;
        let tracked = self.tracked(voice_id)?;
        if tracked.time_stretch_prepared && options.quality != tracked.time_stretch.quality {
            return Err(AudioError::InvalidParameter {
                name: "time stretch quality",
                reason: "choose quality when starting the voice or first enabling time stretch",
            });
        }
        let prepare = !tracked.time_stretch_prepared && options.active();
        let prepared = if prepare {
            let (rate, channels) = tracked.time_stretch_format.ok_or_else(unsupported)?;
            Some(PreparedTimeStretch::new(
                options,
                usize::from(channels),
                rate,
                &self.memory(),
            )?)
        } else {
            None
        };
        let was_prepared = tracked.time_stretch_prepared || prepared.is_some();
        self.send_control(AudioCommand::SetVoiceTimeStretch {
            voice_id,
            options,
            prepared,
        })?;
        let tracked = self.tracked_voices.get_mut(&voice_id).expect("validated voice");
        tracked.time_stretch = options;
        tracked.time_stretch_prepared = was_prepared;
        Ok(())
    }

    pub(super) fn prepare_time_stretch(
        &self,
        options: AudioTimeStretchOptions,
        format: Option<(u32, u16)>,
        required: bool,
    ) -> Result<Option<Box<PreparedTimeStretch>>, AudioError> {
        if !required && !options.active() {
            return Ok(None);
        }
        let (rate, channels) = format.ok_or_else(unsupported)?;
        Ok(Some(PreparedTimeStretch::new(
            options,
            usize::from(channels),
            rate,
            &self.memory(),
        )?))
    }
}

fn unsupported() -> AudioError {
    AudioError::InvalidParameter {
        name: "time stretch",
        reason: "requires a clip or a PCM stream; live generators have their own timing controls",
    }
}

pub(super) fn require_format(tracked: &super::TrackedVoice) -> Result<(u32, u16), AudioError> {
    tracked.time_stretch_format.ok_or_else(unsupported)
}
