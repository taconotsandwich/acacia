use super::super::*;
use crate::command::OutputCommand;

impl MixerEngine {
    pub(in super::super) fn apply_output_lane(&mut self, command: OutputCommand) {
        match command {
            OutputCommand::SetVoiceSpatializer {
                voice_id,
                spatializer,
            } => self.set_voice_spatializer(voice_id, spatializer),
        }
    }

    /// The old renderer's history means nothing to the new one, so a voice
    /// already sounding drops it and comes back over the seek ramp. A voice that
    /// has not rendered yet starts on the new spatializer with nothing to hide.
    fn set_voice_spatializer(
        &mut self,
        voice_id: VoiceId,
        mut spatializer: Option<Box<acacia_audio_spatial::PreparedSpatializers>>,
    ) {
        let ramp = playhead::seek_ramp_frames(self.output_sample_rate);
        let mut sounding = None;
        if let Some(voice) = self.voice_mut(&voice_id) {
            std::mem::swap(&mut voice.spatializer, &mut spatializer);
            sounding = voice.physical_slot;
            if sounding.is_some() && !voice.transition_out && voice.pending_seek.is_none() {
                voice.seek_ramp =
                    FadeState::new_fade_in(ramp, acacia_audio_clock::FadeShape::Linear);
            }
        }
        if let Some(state) = sounding.and_then(|slot| self.spatial_voices.get_mut(slot)) {
            state.reset();
        }
        if spatializer.is_some() {
            self.reclaimer.defer(Reclaim::Command(AudioCommand::Output(
                OutputCommand::SetVoiceSpatializer {
                    voice_id,
                    spatializer,
                },
            )));
        }
    }
}
