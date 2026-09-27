use super::*;

impl MixerEngine {
    pub(super) fn new_active_voice(
        &self,
        id: VoiceId,
        sample_source: VoiceSampleSource,
        clip_sample_rate: u32,
        clip_channels: u16,
        start: VoiceStart,
    ) -> ActiveVoice {
        ActiveVoice::new(
            id,
            sample_source,
            clip_sample_rate,
            clip_channels,
            start,
            self.output_sample_rate,
            self.render_limits.max_pitch,
        )
    }
}

impl ActiveVoice {
    pub(crate) fn advance_ducking(&mut self, sample: u64) -> f32 {
        let frames = sample
            .saturating_sub(self.ducking_sample)
            .min(u64::from(u32::MAX)) as u32;
        self.ducking_sample = self.ducking_sample.max(sample);
        self.ducking_fade.advance_frames(frames)
    }

    pub(crate) fn new(
        id: VoiceId,
        sample_source: VoiceSampleSource,
        clip_sample_rate: u32,
        clip_channels: u16,
        start: VoiceStart,
        output_sample_rate: u32,
        max_pitch: f32,
    ) -> Self {
        let pitch = clamp_pitch(start.pitch, max_pitch);
        let volume = sanitize_volume(start.volume);
        let mut voice = ActiveVoice {
            group_start: None,
            effect_modulation: Default::default(),
            effect_tail: 0,
            key_off: false,
            modulators: start
                .modulators
                .map(|m| m.map(crate::voice::modulation::ModulatorState::new)),
            pcm: std::array::from_fn(|_| None),
            sends: start.sends,
            effects: start.effects,
            tail_remaining: None,
            routing_epoch: 0,
            compensation_tail: 0,
            spatializer: start.spatializer,
            marker_writer: start
                .monitor
                .as_ref()
                .and_then(crate::VoiceMonitor::take_marker_writer),
            monitor: start.monitor,
            id,
            sample_source,
            release_source: None,
            clip_sample_rate,
            clip_channels,
            playback_position: start.start_frame.saturating_mul(u64::from(clip_channels)),
            resample_phase: 0.0,
            resample_history: Default::default(),
            bus: start.bus,
            priority: start.priority,
            volume,
            volume_fade: FadeState::new_instant(volume),
            ducking_fade: FadeState::new_transition(
                sanitize_volume(start.ducking.initial).min(1.0),
                sanitize_volume(start.ducking.target).min(1.0),
                start.ducking.fade.duration_samples(output_sample_rate),
                start.ducking.fade.shape,
            ),
            ducking_sample: start.ducking.dsp_sample,
            fade_points: Default::default(),
            pitch,
            tape: FadeState::new_instant(1.0),
            pan: sanitize_pan(start.pan),
            looping: start.looping,
            loop_region: start.loop_region,
            state: VoiceState::Playing,
            fade: FadeState::new_fade_in(
                start.fade_in.duration_samples(output_sample_rate),
                start.fade_in.shape,
            ),
            seek_ramp: FadeState::new_instant(1.0),
            pending_seek: None,
            pending_stop: None,
            spatial: start.spatial,
        };
        voice
            .effect_modulation
            .sync(&mut voice.effects, &voice.modulators);
        if start.key_off {
            voice.key_off();
        }
        voice
    }
}
