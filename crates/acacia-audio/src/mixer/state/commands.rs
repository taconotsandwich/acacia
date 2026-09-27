use super::*;
use crate::PlaybackState;
use crate::command::{AudioCommand, VoiceStart};
use crate::mixer::reclaim::Reclaim;
use crate::mixer::voice_table::{ScheduledVoice, TableInsert};
use crate::voice::fade::FadeState;

mod limits;
mod start;

const MIN_PITCH: f32 = 1.0 / 16.0;

impl MixerEngine {
    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub fn apply_command(&mut self, mut command: AudioCommand) -> Result<(), AudioCommand> {
        let objects = match &command {
            AudioCommand::StopVoice { voice_id, .. }
            | AudioCommand::StopVoiceAt { voice_id, .. } => self.transition_reclaims(*voice_id),
            AudioCommand::TransitionGroup(group) => {
                2 + group.old.len().min(crate::command::MAX_GROUP_VOICES)
            }
            AudioCommand::PlayGroup(group) => {
                1 + 2 * group.commands.len().min(crate::command::MAX_GROUP_VOICES)
            }
            _ => 2,
        };
        if !self.reclaimer.prepare_objects(objects) {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        if self.command_exceeds_render_limits(&command) {
            if let AudioCommand::TransitionGroup(group) = &command {
                let now = self.clock.current_samples();
                for &id in &group.old {
                    self.stop_voice(id, crate::Fade::NONE, now);
                }
            }
            self.diagnostics.reject_voice();
            command.report_retired(PlaybackState::Rejected, self.clock.current_samples());
            self.reclaimer.defer(Reclaim::Command(command));
            return Ok(());
        }

        self.apply_prepared_command(command);
        Ok(())
    }

    fn apply_prepared_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::TransitionGroup(group) => self.install_transition(group),
            AudioCommand::PlayGroup(mut group) => {
                for slot in &mut group.commands {
                    let command = slot.take().expect("validated group start");
                    let id = match &command {
                        AudioCommand::PlayVoice { voice_id, .. }
                        | AudioCommand::PlayStream { voice_id, .. }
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
            AudioCommand::PlayOscillator {
                voice_id,
                oscillator,
                start,
            } => {
                let start_at = start.start_at;
                let voice = self.new_active_voice(
                    voice_id,
                    VoiceSampleSource::Oscillator(crate::voice::oscillator::Oscillator::new(
                        oscillator,
                    )),
                    self.output_sample_rate,
                    1,
                    start,
                );
                self.start_voice_at(voice, start_at);
            }
            AudioCommand::SetOscillator {
                voice_id,
                oscillator,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let VoiceSampleSource::Oscillator(source) = &mut voice.sample_source
                {
                    source.set_options(oscillator);
                }
            }
            AudioCommand::SetLatencyCompensation { compensation } => {
                if let Some(retired) = std::mem::replace(&mut self.compensation, compensation) {
                    self.reclaimer.defer(Reclaim::Compensation(retired));
                }
            }
            AudioCommand::SetBusGraph { graph } => {
                let retired = if graph.limits == self.render_limits
                    && graph.sample_rate == self.output_sample_rate
                {
                    // The replacement shares the bus meters but brings new
                    // effects.
                    for bus in graph.buses.iter() {
                        bus.meter.reset_effect_meters();
                    }
                    if let Some(compensation) = &mut self.compensation {
                        compensation.disable();
                    }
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
                self.stop_voice(voice_id, fade, sample);
            }
            AudioCommand::StopVoiceAt {
                voice_id,
                dsp_sample,
                fade,
            } => {
                self.stop_voice_at(voice_id, dsp_sample, fade);
            }
            AudioCommand::PauseVoice { voice_id } => {
                self.pause_transition_sources(voice_id, true);
                let sample = self.clock.current_samples();
                if let Some(voice) = self.voice_mut(&voice_id)
                    && voice.state != VoiceState::Stopping
                {
                    voice.state = VoiceState::Paused;
                    voice.report(PlaybackState::Paused, sample);
                }
            }
            AudioCommand::ResumeVoice { voice_id } => {
                self.pause_transition_sources(voice_id, false);
                let sample = self.clock.current_samples();
                let scheduled = self.scheduled_voices.get_mut(&voice_id).is_some()
                    || self
                        .transitions
                        .iter()
                        .flatten()
                        .any(|group| group.contains(voice_id));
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
            AudioCommand::SetVoiceDucking {
                voice_id,
                gain,
                fade,
                dsp_sample,
            } => {
                let rate = self.output_sample_rate;
                let now = self.clock.current_samples();
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let at = now.max(voice.ducking_sample);
                    voice.advance_ducking(at);
                    let late = at.saturating_sub(dsp_sample).min(u64::from(u32::MAX)) as u32;
                    voice.ducking_fade = FadeState::new_transition(
                        voice.ducking_fade.current,
                        sanitize_volume(gain).min(1.0),
                        fade.duration_samples(rate).saturating_sub(late),
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetVoiceFadePoints {
                voice_id,
                mut curve,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    std::mem::swap(&mut voice.fade_points, &mut curve);
                }
                self.reclaimer.defer(Reclaim::FadeCurve(curve));
            }
            AudioCommand::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
            } => {
                if slot < crate::MAX_MODULATORS
                    && modulator.is_none_or(|m| m.validate().is_ok())
                    && let Some(voice) = self.voice_mut(&voice_id)
                {
                    voice.modulators[slot] =
                        modulator.map(crate::voice::modulation::ModulatorState::new);
                    voice
                        .effect_modulation
                        .sync(&mut voice.effects, &voice.modulators);
                    if voice.key_off {
                        voice.key_off();
                    }
                }
            }
            AudioCommand::SetBusFadePoints { bus, mut curve } => {
                if let Some(bus) = self.find_bus_mut(bus) {
                    std::mem::swap(&mut bus.fade_points, &mut curve);
                }
                self.reclaimer.defer(Reclaim::FadeCurve(curve));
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
            AudioCommand::SetVoiceSend { voice_id, send } => {
                if self.graph.find_bus_mut(send.bus).is_some()
                    && let Some(voice) = self.voice_mut(&voice_id)
                {
                    let _ = crate::voice::routing::update_send(&mut voice.sends, send);
                }
            }
            command @ (AudioCommand::SetBusEffect { .. }
            | AudioCommand::SetBusEffectParam { .. }
            | AudioCommand::SetBusEffectBypass { .. }
            | AudioCommand::SetVoiceEffect { .. }
            | AudioCommand::SetVoiceEffectParam { .. }
            | AudioCommand::SetVoiceEffectBypass { .. }
            | AudioCommand::SetVoicePreset { .. }) => self.apply_effect_command(command),
            AudioCommand::SetBusAnalyzer {
                bus,
                slot,
                analyzer,
            } => {
                if let Some(retired) = self.graph.set_analyzer(bus, slot, analyzer) {
                    retired.finish();
                    self.reclaimer.defer(Reclaim::Analyzer(retired));
                }
            }
            AudioCommand::SetVoiceAnalyzer {
                voice_id,
                slot,
                analyzer,
            } => {
                let retired = match self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.pcm.get_mut(slot))
                {
                    Some(entry) => std::mem::replace(entry, analyzer),
                    None => analyzer,
                };
                if let Some(retired) = retired {
                    retired.finish();
                    self.reclaimer.defer(Reclaim::Analyzer(retired));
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
            command @ (AudioCommand::SetBusMute { .. }
            | AudioCommand::SetBusSolo { .. }
            | AudioCommand::SetBusPause { .. }) => self.apply_bus_flag_command(command),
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
    }

    fn apply_bus_flag_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetBusMute { bus_id, muted } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.muted = muted;
                }
            }
            AudioCommand::SetBusSolo { bus_id, soloed } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.soloed = soloed;
                }
            }
            AudioCommand::SetBusPause { bus_id, paused } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.paused = paused;
                }
            }
            _ => unreachable!("bus flag command dispatch"),
        }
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

    fn start_voice_at(&mut self, voice: ActiveVoice, start_at: Option<u64>) {
        if let Some(dsp_sample) = start_at.filter(|sample| *sample > self.clock.current_samples()) {
            self.insert_scheduled(ScheduledVoice { dsp_sample, voice });
        } else {
            self.insert_active(voice, self.clock.current_samples());
        }
    }

    pub(super) fn insert_active(&mut self, voice: ActiveVoice, sample: u64) {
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
        if let Some(scheduled) = self.scheduled_voices.get_mut(voice_id) {
            return Some(&mut scheduled.voice);
        }
        self.transitions
            .iter_mut()
            .flatten()
            .flat_map(|group| group.voices.iter_mut().flatten())
            .find(|voice| voice.id == *voice_id)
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
