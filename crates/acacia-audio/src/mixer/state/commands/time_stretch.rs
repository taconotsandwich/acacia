use super::*;
use crate::voice::time_stretch::PreparedTimeStretch;

impl MixerEngine {
    /// Install the prepared processor when tempo processing is first enabled,
    /// and update the options of the one the voice already owns.
    pub(super) fn set_voice_time_stretch(
        &mut self,
        voice_id: VoiceId,
        options: crate::TimeStretchOptions,
        mut prepared: Option<Box<PreparedTimeStretch>>,
    ) {
        if let Some(voice) = self.voice_mut(&voice_id) {
            if voice.time_stretch.is_none()
                && let Some(mut next) = prepared.take()
            {
                let position = (voice.playback_position / u64::from(voice.clip_channels)) as f64
                    + voice.resample_phase;
                next.read_frame = position.floor() as u64;
                next.emitted_position = position;
                voice.resample_phase = position.fract() / f64::from(options.tempo);
                voice.resample_history.clear();
                voice.time_stretch = Some(next);
            }
            if let Some(processor) = &mut voice.time_stretch {
                processor.options = options;
            }
        }
        if let Some(retired) = prepared {
            self.reclaimer.defer(Reclaim::TimeStretch(retired));
        }
    }
}
