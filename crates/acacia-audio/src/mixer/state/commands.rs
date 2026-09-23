use super::*;
use crate::PlaybackState;
use crate::command::{AudioCommand, VoiceStart};
use crate::mixer::reclaim::Reclaim;
use crate::mixer::voice_table::{ScheduledVoice, TableInsert};
use crate::voice::fade::FadeState;

const MIN_PITCH: f32 = 1.0 / 16.0;

impl MixerEngine {
    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub fn apply_command(&mut self, mut command: AudioCommand) -> Result<(), AudioCommand> {
        if !self.can_accept_command() {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        if self.command_exceeds_render_limits(&command) {
            self.diagnostics.reject_voice();
            command.report_retired(PlaybackState::Rejected, self.clock.current_samples());
            self.reclaimer.defer(Reclaim::Command(command));
            return Ok(());
        }

        match command {
            AudioCommand::SetBusGraph { graph } => {
                let retired = if graph.limits == self.render_limits
                    && graph.sample_rate == self.output_sample_rate
                {
                    std::mem::replace(&mut self.graph, graph)
                } else {
                    graph
                };
                self.reclaimer.defer(Reclaim::Graph(retired));
            }
            AudioCommand::PlayVoice {
                voice_id,
                source: _,
                clip_data,
                clip_sample_rate,
                clip_channels,
                start,
            } => {
                let start_at = start.start_at;
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Buffer(clip_data),
                    clip_sample_rate,
                    clip_channels,
                    start,
                );
                self.start_voice_at(voice, start_at);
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
                let start_at = start.start_at;
                let mut voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Stream(stream),
                    sample_rate,
                    channels,
                    start,
                );
                voice.release_source = release.map(|release| release.claim());
                self.start_voice_at(voice, start_at);
            }
            AudioCommand::KeyOffVoice { voice_id } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.key_off();
                }
            }
            AudioCommand::StopVoice { voice_id, fade } => {
                let sample = self.clock.current_samples();
                if let Some(scheduled) = self.scheduled_voices.take(&voice_id) {
                    scheduled.voice.report(PlaybackState::Stopped, sample);
                    self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
                }
                let duration = fade.duration_samples(self.output_sample_rate);
                if duration == 0 {
                    if let Some(voice) = self.active_voices.take(&voice_id) {
                        voice.report(PlaybackState::Stopped, sample);
                        self.reclaimer.defer(Reclaim::Voice(voice));
                    }
                } else if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.fade =
                        FadeState::new_transition(voice.fade.current, 0.0, duration, fade.shape);
                    voice.state = VoiceState::Stopping;
                    voice.report(PlaybackState::Stopping, sample);
                }
            }
            AudioCommand::PauseVoice { voice_id } => {
                let sample = self.clock.current_samples();
                if let Some(voice) = self.voice_mut(&voice_id)
                    && voice.state != VoiceState::Stopping
                {
                    voice.state = VoiceState::Paused;
                    voice.report(PlaybackState::Paused, sample);
                }
            }
            AudioCommand::ResumeVoice { voice_id } => {
                let sample = self.clock.current_samples();
                let scheduled = self.scheduled_voices.get_mut(&voice_id).is_some();
                if let Some(voice) = self.voice_mut(&voice_id)
                    && voice.state == VoiceState::Paused
                {
                    voice.state = VoiceState::Playing;
                    voice.report(
                        if scheduled {
                            PlaybackState::Scheduled
                        } else {
                            PlaybackState::Playing
                        },
                        sample,
                    );
                }
            }
            AudioCommand::SetVoiceVolume {
                voice_id,
                volume,
                fade,
            } => {
                let output_sample_rate = self.output_sample_rate;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let volume = sanitize_volume(volume);
                    voice.volume = volume;
                    voice.volume_fade = FadeState::new_transition(
                        voice.volume_fade.current,
                        volume,
                        fade.duration_samples(output_sample_rate),
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetVoicePitch { voice_id, pitch } => {
                let max_pitch = self.render_limits.max_pitch;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.pitch = clamp_pitch(pitch, max_pitch);
                }
            }
            AudioCommand::SetVoicePan { voice_id, pan } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.pan = sanitize_pan(pan);
                }
            }
            AudioCommand::SetVoicePosition { voice_id, position } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let spatial = voice.spatial.get_or_insert_with(SpatialParams::default);
                    spatial.position = position;
                    spatial.velocity = glam::Vec3::ZERO;
                }
            }
            AudioCommand::SetVoiceCone { voice_id, cone } => {
                if let Some(spatial) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.spatial.as_mut())
                {
                    spatial.cone = cone;
                }
            }
            AudioCommand::SetVoiceOcclusion {
                voice_id,
                occlusion,
            } => {
                if let Some(spatial) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.spatial.as_mut())
                {
                    spatial.occlusion = occlusion;
                }
            }
            AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
                let replaced = if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.spatial.replace(spatial)
                } else {
                    self.reclaimer.defer(Reclaim::Spatial(spatial));
                    None
                };
                if let Some(spatial) = replaced {
                    self.reclaimer.defer(Reclaim::Spatial(spatial));
                }
            }
            AudioCommand::UpdateVoice {
                voice_id,
                volume,
                pitch,
                pan,
                spatial,
            } => {
                let max_pitch = self.render_limits.max_pitch;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let volume = sanitize_volume(volume);
                    if voice.volume != volume {
                        voice.volume = volume;
                        voice.volume_fade = FadeState::new_instant(volume);
                    }
                    voice.pitch = clamp_pitch(pitch, max_pitch);
                    voice.pan = sanitize_pan(pan);
                    let replaced = std::mem::replace(&mut voice.spatial, spatial);
                    if let Some(spatial) = replaced {
                        self.reclaimer.defer(Reclaim::Spatial(spatial));
                    }
                } else if let Some(spatial) = spatial {
                    self.reclaimer.defer(Reclaim::Spatial(spatial));
                }
            }
            AudioCommand::SetBusVolume { bus, volume, fade } => {
                let duration = fade.duration_samples(self.output_sample_rate);
                if let Some(bus) = self.find_bus_mut(bus) {
                    bus.volume = sanitize_volume(volume);
                    bus.fade = FadeState::new_transition(
                        bus.fade.current,
                        bus.volume,
                        duration,
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetBusSnapshot { bus, ramp } => {
                if ramp.from_db.is_finite()
                    && ramp.to_db.is_finite()
                    && let Some(bus) = self.find_bus_mut(bus)
                {
                    bus.snapshot = ramp;
                }
            }
            AudioCommand::SetBusEffect {
                bus,
                slot,
                effect,
                bypass,
            } => {
                let retired = if let Some(bus) = self
                    .graph
                    .find_bus_mut(bus)
                    .filter(|_| slot < crate::dsp::chain::MAX_BUS_EFFECTS)
                {
                    bus.effects.bypass[slot] = bypass;
                    std::mem::replace(&mut bus.effects.slots[slot], effect)
                } else {
                    effect
                };
                if let Some(effect) = retired {
                    self.reclaimer.defer(Reclaim::Effect(effect));
                }
            }
            AudioCommand::SetBusEffectParam {
                bus,
                slot,
                index,
                value,
            } => {
                if let Some(effect) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|b| b.effects.slots.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    effect.set_param(index, value);
                }
            }
            AudioCommand::SetBusEffectBypass { bus, slot, bypass } => {
                if let Some(flag) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|b| b.effects.bypass.get_mut(slot))
                {
                    *flag = bypass;
                }
            }
            AudioCommand::SetBusSend {
                source,
                target,
                level,
                tap,
            } => {
                self.graph.layout.set_send(source, target, level, tap);
            }
            AudioCommand::SetBusSidechain { bus, sidechain } => {
                self.graph.layout.set_sidechain(bus, sidechain);
            }
            AudioCommand::SetVcaVolume { vca, volume, fade } => {
                if let Some(vca) = self.graph.vcas.get_mut(vca as usize) {
                    vca.volume = sanitize_volume(volume);
                    vca.fade = FadeState::new_transition(
                        vca.fade.current,
                        vca.volume,
                        fade.duration_samples(self.output_sample_rate),
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetBusMute { bus_id, muted } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.muted = muted;
                }
            }
            AudioCommand::SetBusPause { bus_id, paused } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.paused = paused;
                }
            }
            AudioCommand::SetListenerState {
                position,
                forward,
                up,
                velocity,
            } => {
                self.listener.position = position;
                self.listener.forward = forward;
                self.listener.up = up;
                self.listener.velocity = velocity;
            }
            AudioCommand::SetMasterVolume { volume } => {
                self.master_volume = sanitize_volume(volume);
            }
            AudioCommand::SetSpeedOfSound { speed } => {
                if speed.is_finite() && speed > 0.0 {
                    self.speed_of_sound = speed;
                }
            }
            AudioCommand::SetDspClockPause { paused } => {
                self.clock.set_paused(paused);
            }
            AudioCommand::SeekVoice { voice_id, frame } => {
                self.queue_seek(voice_id, frame);
            }
            AudioCommand::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.set_loop(looping, loop_region);
                }
            }
            AudioCommand::ReplaceStream {
                voice_id,
                stream,
                release,
                start_frame,
                looping,
                loop_region,
                offset_seconds,
            } => {
                self.queue_stream_replacement(voice_id, stream, release, |stream, release| {
                    playhead::StreamReplacement {
                        stream,
                        release,
                        start_frame,
                        looping,
                        loop_region,
                        offset_seconds,
                    }
                });
            }
        }
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn dispatch_scheduled(&mut self) {
        self.dispatch_scheduled_at(self.clock.current_samples());
    }

    pub(super) fn dispatch_scheduled_at(&mut self, current: u64) {
        while let Some(scheduled) = self.scheduled_voices.take_next_ready(current) {
            self.insert_active(scheduled.voice, current);
        }
    }

    fn command_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        if let AudioCommand::PlayVoice {
            start,
            clip_data,
            clip_channels,
            ..
        } = command
            && let Some(region) = &start.loop_region
            && (*clip_channels == 0
                || region.start >= region.end
                || region.end > (clip_data.len() / usize::from(*clip_channels)) as u64)
        {
            return true;
        }
        let stream_shape = match command {
            AudioCommand::PlayStream {
                stream,
                release,
                start,
                ..
            } => Some((stream, release.as_ref(), start.loop_region.as_ref())),
            AudioCommand::ReplaceStream {
                stream,
                release,
                loop_region,
                ..
            } => Some((stream, release.as_ref(), loop_region.as_ref())),
            _ => None,
        };
        if let Some((stream, release, loop_region)) = stream_shape {
            let stream = stream.monitor();
            let release = release.map(|release| release.monitor());
            if release.is_some_and(|release| {
                release.sample_rate() != stream.sample_rate()
                    || release.channels() != stream.channels()
                    || loop_region.is_none()
            }) {
                return true;
            }
            if loop_region.is_some_and(|region| {
                region.start >= region.end
                    || region.end > u64::MAX / u64::from(stream.channels().max(1))
            }) {
                return true;
            }
        }
        let (sample_rate, channels) = match command {
            AudioCommand::PlayVoice {
                clip_data,
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                if *clip_channels != 0 && clip_data.len() % usize::from(*clip_channels) != 0 {
                    return true;
                }
                (*clip_sample_rate, *clip_channels)
            }
            AudioCommand::PlayStream { stream, .. }
            | AudioCommand::ReplaceStream { stream, .. } => {
                let stream = stream.monitor();
                (stream.sample_rate(), stream.channels())
            }
            _ => return false,
        };
        if sample_rate == 0 || channels == 0 || channels > self.render_limits.max_source_channels {
            return true;
        }
        sample_rate as f64 / self.output_sample_rate as f64
            > f64::from(self.render_limits.max_rate_ratio)
    }

    fn new_active_voice(
        &self,
        id: VoiceId,
        sample_source: VoiceSampleSource,
        clip_sample_rate: u32,
        clip_channels: u16,
        start: VoiceStart,
    ) -> ActiveVoice {
        let pitch = clamp_pitch(start.pitch, self.render_limits.max_pitch);
        let volume = sanitize_volume(start.volume);
        ActiveVoice {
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
            pitch,
            pan: sanitize_pan(start.pan),
            looping: start.looping,
            loop_region: start.loop_region,
            state: VoiceState::Playing,
            fade: FadeState::new_fade_in(
                start.fade_in.duration_samples(self.output_sample_rate),
                start.fade_in.shape,
            ),
            seek_ramp: FadeState::new_instant(1.0),
            pending_seek: None,
            spatial: start.spatial,
        }
    }

    fn start_voice_at(&mut self, voice: ActiveVoice, start_at: Option<u64>) {
        if let Some(dsp_sample) = start_at.filter(|sample| *sample > self.clock.current_samples()) {
            self.insert_scheduled(ScheduledVoice { dsp_sample, voice });
        } else {
            self.insert_active(voice, self.clock.current_samples());
        }
    }

    fn insert_active(&mut self, voice: ActiveVoice, sample: u64) {
        voice.report(
            if voice.state == VoiceState::Paused {
                PlaybackState::Paused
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

    pub(super) fn voice_mut(&mut self, voice_id: &VoiceId) -> Option<&mut ActiveVoice> {
        if let Some(voice) = self.active_voices.get_mut(voice_id) {
            return Some(voice);
        }
        self.scheduled_voices
            .get_mut(voice_id)
            .map(|scheduled| &mut scheduled.voice)
    }
}

fn clamp_pitch(pitch: f32, max_pitch: f32) -> f32 {
    if pitch.is_finite() {
        pitch.clamp(MIN_PITCH, max_pitch)
    } else {
        1.0
    }
}

fn sanitize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.max(0.0)
    } else {
        1.0
    }
}

fn sanitize_pan(pan: f32) -> f32 {
    if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}
