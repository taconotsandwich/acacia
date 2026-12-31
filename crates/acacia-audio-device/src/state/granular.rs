use super::{AudioState, oscillator::StartSource};
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_voice::voice::granular::invalid;
use acacia_audio_voice::{voice::granular::AudioGranularOptions, voice::granular::GranularMonitor};

pub(crate) struct TrackedGranular {
    pub options: AudioGranularOptions,
    pub monitor: GranularMonitor,
    pub duration: f64,
}

impl AudioState {
    /// Start a grain generator over a buffered mono/stereo clip. Standard voice
    /// effects, scheduling, spatialization, pause, stop, and key-off apply.
    /// Key-off stops spawning and lets active grains finish their windows.
    pub fn play_granular(
        &mut self,
        clip: &AudioClip,
        granular: AudioGranularOptions,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        self.play_source(StartSource::Granular(clip, granular), options)
    }

    pub fn granular(&self, voice: AudioVoiceId) -> Result<AudioGranularOptions, AudioError> {
        Ok(self.tracked_granular(voice)?.options)
    }

    pub fn granular_monitor(&self, voice: AudioVoiceId) -> Result<GranularMonitor, AudioError> {
        Ok(self.tracked_granular(voice)?.monitor.clone())
    }

    /// Change future grains without restarting active grains or the playhead.
    /// Pool capacity is fixed at creation; changing max_grains is rejected.
    pub fn set_granular(&mut self, voice_id: AudioVoiceId, options: AudioGranularOptions) -> Result<(), AudioError> {
        options.validate()?;
        if options.max_grains != self.tracked_granular(voice_id)?.options.max_grains {
            return Err(invalid("max_grains", "cannot change an active grain pool's capacity"));
        }
        self.send_control(AudioCommand::SetGranular { voice_id, options })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("tracked granular voice")
            .granular
            .as_mut()
            .expect("granular source")
            .options = options;
        Ok(())
    }

    /// Move the source playhead, optionally interpolating over 0..=600 seconds.
    /// Existing grains finish normally; this affects future grain origins only.
    pub fn seek_granular(
        &self,
        voice_id: AudioVoiceId,
        seconds: f64,
        interpolation_seconds: f32,
    ) -> Result<(), AudioError> {
        let source = self.tracked_granular(voice_id)?;
        if !seconds.is_finite()
            || !(0.0..=source.duration).contains(&seconds)
            || !interpolation_seconds.is_finite()
            || !(0.0..=600.0).contains(&interpolation_seconds)
        {
            return Err(invalid(
                "granular seek",
                "requires a position inside the clip and interpolation in 0..=600 seconds",
            ));
        }
        self.send_control(AudioCommand::SeekGranular {
            voice_id,
            seconds,
            interpolation_seconds,
        })
    }

    fn tracked_granular(&self, voice: AudioVoiceId) -> Result<&TrackedGranular, AudioError> {
        self.tracked(voice)?
            .granular
            .as_ref()
            .ok_or_else(|| invalid("voice", "is not a granular generator"))
    }
}
