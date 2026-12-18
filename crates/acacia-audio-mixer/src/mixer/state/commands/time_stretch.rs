use super::*;
use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;

impl MixerEngine {
    /// Install the prepared processor when tempo processing is first enabled,
    /// and update the options of the one the voice already owns.
    pub(super) fn set_voice_time_stretch(
        &mut self,
        voice_id: AudioVoiceId,
        options: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
        mut prepared: Option<Box<PreparedTimeStretch>>,
    ) {
        if let Some(voice) = self.voice_mut(&voice_id) {
            voice.install_time_stretch(&mut prepared);
            if let Some(processor) = &mut voice.time_stretch {
                processor.options = options;
            }
        }
        if let Some(retired) = prepared {
            self.reclaimer.defer(Reclaim::TimeStretch(retired));
        }
    }
}
