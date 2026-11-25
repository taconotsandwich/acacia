use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;

use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;

use super::*;
use acacia_audio_clock::FadeInternal;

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
            self.render_limits.max_playback_rate,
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
        max_playback_rate: f32,
    ) -> Self {
        let playback_rate = clamp_playback_rate(start.playback_rate, max_playback_rate);
        let volume = sanitize_volume(start.volume);
        let mut voice = ActiveVoice {
            reverb: Default::default(),
            listener_occlusion: [None; acacia_audio_spatial::MAX_LISTENERS],
            paths: Default::default(),
            ambisonic: start.ambisonic,
            mix_matrix: start.mix_matrix,
            default_mix_matrix: start.default_mix_matrix,
            physical_slot: None,
            time_stretch: start.time_stretch,
            time_stretch_routes: [None, None],
            group_start: None,
            preset_pending: start.preset_pending,
            effect_tail: 0,
            key_off: false,
            modulators: start
                .modulators
                .map(|m| m.map(acacia_audio_voice::voice::modulation::ModulatorState::new)),
            pcm: std::array::from_fn(|_| None),
            sends: start.sends,
            send_automation: Default::default(),
            effects: start.effects,
            tail_remaining: None,
            routing_epoch: 0,
            compensation_tail: 0,
            spatializer: start.spatializer,
            listeners: start.listeners,
            marker_writer: start
                .monitor
                .as_ref()
                .and_then(acacia_audio_voice::voice::monitor::VoiceMonitor::take_marker_writer),
            monitor: start.monitor,
            id,
            sample_source,
            release_source: None,
            clip_sample_rate,
            clip_channels,
            playback_position: start.start_frame.saturating_mul(u64::from(clip_channels)),
            resample_phase: 0.0,
            resample_history: acacia_audio_core::resample::ResampleHistory::new(
                start.resample_history,
            ),
            bus: start.bus,
            priority: start.priority,
            protected: start.protected,
            virtualization: start.virtualization,
            virtual_away: false,
            evicted_voice: start.evicted_voice,
            volume,
            volume_fade: FadeState::new_instant(volume),
            ducking_fade: FadeState::new_transition(
                sanitize_volume(start.ducking.initial).min(1.0),
                sanitize_volume(start.ducking.target).min(1.0),
                start.ducking.fade.duration_samples(output_sample_rate),
                start.ducking.fade.shape,
            ),
            ducking_sample: start.ducking.dsp_sample,
            gain_automation: Default::default(),
            pan_automation: Default::default(),
            transpose_automation: Default::default(),
            playback_rate,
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
            transition_out: false,
            pending_seek: None,
            pending_stop: None,
            start_at: start.start_at,
            spatial: start.spatial,
        };
        if let Some(processor) = &mut voice.time_stretch {
            processor.read_frame = start.start_frame;
            processor.emitted_position = start.start_frame as f64;
        }
        voice.effects.sync_modulation(&voice.modulators);
        if start.key_off {
            voice.key_off();
        }
        voice
    }
}

impl MixerEngine {
    pub(super) fn start_voice(&mut self, mut voice: ActiveVoice) {
        if let Some(victim) = voice.evicted_voice.take() {
            self.evict_voice(victim, self.clock.current_samples());
        }
        if voice
            .start_at
            .as_ref()
            .is_some_and(|at| at.dsp_sample() > self.clock.current_samples())
        {
            self.insert_scheduled(ScheduledVoice { voice });
        } else {
            self.insert_active(voice, self.clock.current_samples());
        }
    }

    pub(in crate::mixer::state) fn insert_active(&mut self, voice: ActiveVoice, sample: u64) {
        if let Some(at) = &voice.start_at {
            at.trigger();
        }
        voice.report(
            if voice.state == VoiceState::Paused {
                PlaybackState::Paused
            } else if voice.preset_pending {
                PlaybackState::Scheduled
            } else {
                PlaybackState::Playing
            },
            sample,
        );
        for spatial in &mut self.spatial_voices {
            if spatial.voice == Some(voice.id) {
                spatial.reset();
            }
        }
        match self.active_voices.insert(voice) {
            TableInsert::Inserted => {}
            TableInsert::Replaced(voice) | TableInsert::Evicted(voice) => {
                voice.report(PlaybackState::Evicted, sample);
                self.reclaimer.defer(Reclaim::Voice(voice));
            }
            TableInsert::Rejected(voice) => {
                voice.report(PlaybackState::Rejected, sample);
                self.diagnostics.reject_voice();
                self.reclaimer.defer(Reclaim::Voice(voice));
            }
        }
    }

    fn insert_scheduled(&mut self, scheduled: ScheduledVoice) {
        let sample = self.clock.current_samples();
        scheduled.voice.report(PlaybackState::Scheduled, sample);
        match self.scheduled_voices.insert(scheduled) {
            TableInsert::Inserted => {}
            TableInsert::Replaced(scheduled) | TableInsert::Evicted(scheduled) => {
                scheduled.voice.report(PlaybackState::Evicted, sample);
                self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
            }
            TableInsert::Rejected(scheduled) => {
                scheduled.voice.report(PlaybackState::Rejected, sample);
                self.diagnostics.reject_scheduled();
                self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
            }
        }
    }
}

impl MixerEngine {
    pub(super) fn apply_start_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::PlayGroup(mut group) => {
                for slot in &mut group.commands {
                    let command = slot.take().expect("validated group start");
                    let id = match &command {
                        AudioCommand::PlayVoice { voice_id, .. }
                        | AudioCommand::PlayStream { voice_id, .. }
                        | AudioCommand::PlayGranular { voice_id, .. }
                        | AudioCommand::PlayMidi { voice_id, .. }
                        | AudioCommand::PlaySourceGraph { voice_id, .. }
                        | AudioCommand::PlayOscillator { voice_id, .. } => *voice_id,
                        _ => unreachable!("validated group contains only starts"),
                    };
                    self.apply_prepared_command(command);
                    let sample = self.clock.current_samples();
                    if let Some(voice) = self.voice_mut(&id) {
                        voice.group_start = Some(Arc::clone(&group.start));
                        voice.report(PlaybackState::Scheduled, sample);
                    } else {
                        group.start.cancel();
                    }
                }
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::PlayGroup(group)));
            }
            AudioCommand::PlayVoice {
                voice_id,
                source: _,
                clip_data,
                clip_sample_rate,
                clip_channels,
                start,
            } => {
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Buffer(clip_data),
                    clip_sample_rate,
                    clip_channels,
                    start,
                );
                self.start_voice(voice);
            }
            AudioCommand::PlayStream {
                voice_id,
                stream,
                release,
                start,
            } => {
                let stream = stream.claim();
                let sample_rate = stream.sample_rate();
                let channels = stream.channels();
                let mut voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Stream(stream),
                    sample_rate,
                    channels,
                    start,
                );
                voice.release_source = release.map(|release| release.claim());
                self.start_voice(voice);
            }
            _ => unreachable!("start commands are routed by apply_prepared_command"),
        }
    }
}
