use super::*;
use crate::PlaybackState;
use crate::command::{AudioCommand, VoiceStart};
use crate::mixer::reclaim::Reclaim;
use crate::mixer::voice_table::{ScheduledVoice, TableInsert};
use crate::voice::fade::FadeState;

mod generators;
mod limits;
mod listeners;
mod modulation;
mod routing;
mod spatial;
mod start;
mod time_stretch;

const MIN_PLAYBACK_RATE: f32 = 1.0 / 16.0;

impl MixerEngine {
    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub fn apply_command(&mut self, mut command: AudioCommand) -> Result<(), AudioCommand> {
        if let AudioCommand::Captured(captured) = command {
            return self.apply_captured_command(captured);
        }
        let objects = self.command_reclaims(&command);
        if !self.reclaimer.prepare_objects(objects) {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        if self.command_exceeds_render_limits(&command) {
            if let AudioCommand::TransitionGroup(group) = &command
                && !group.overlap
            {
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

    fn command_reclaims(&self, command: &AudioCommand) -> usize {
        match command {
            AudioCommand::ReplaceStream { .. } => 3,
            AudioCommand::StopVoice { voice_id, .. } => self.transition_reclaims(*voice_id),
            AudioCommand::StopVoiceAt { voice_id, .. } => self.transition_reclaims(*voice_id) + 1,
            AudioCommand::TransitionGroup(group) => {
                2 + group.old.len().min(crate::command::MAX_GROUP_VOICES + 1)
            }
            AudioCommand::PlayGroup(group) => {
                1 + 2 * group.commands.len().min(crate::command::MAX_GROUP_VOICES)
            }
            AudioCommand::Captured(captured) => captured
                .command
                .as_ref()
                .map_or(1, |inner| 1 + self.command_reclaims(inner)),
            _ => 2,
        }
    }

    #[allow(clippy::result_large_err)]
    fn apply_captured_command(
        &mut self,
        mut captured: Box<crate::command_capture::CapturedCommand>,
    ) -> Result<(), AudioCommand> {
        let inner = captured
            .command
            .as_ref()
            .expect("captured command owns payload");
        if !self
            .reclaimer
            .prepare_objects(1 + self.command_reclaims(inner))
        {
            return Err(AudioCommand::Captured(captured));
        }
        let inner = captured
            .command
            .take()
            .expect("captured command owns payload");
        match self.apply_command(inner) {
            Ok(()) => {
                captured
                    .receipt
                    .applied(self.command_position.command(self.clock.current_samples()));
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::Captured(captured)));
                Ok(())
            }
            Err(inner) => {
                captured.command = Some(inner);
                Err(AudioCommand::Captured(captured))
            }
        }
    }

    fn apply_prepared_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::Captured(_) => {
                unreachable!("capture envelopes are unwrapped before dispatch")
            }
            AudioCommand::SetAmbisonicRotation { voice_id, rotation } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let Some(ambisonic) = &mut voice.ambisonic
                {
                    ambisonic.options.rotation =
                        crate::channels::ambisonics::normalize_rotation(rotation)
                            .expect("validated rotation");
                }
            }
            AudioCommand::SetVoiceMixMatrix {
                voice_id,
                mut matrix,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    std::mem::swap(&mut voice.mix_matrix, &mut matrix);
                }
                if let Some(matrix) = matrix {
                    self.reclaimer.defer(Reclaim::MixMatrix(matrix));
                }
            }
            AudioCommand::UpdateMusicalDeadlines(update) => {
                update.apply();
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::UpdateMusicalDeadlines(
                        update,
                    )));
            }
            AudioCommand::SetVoiceTimeStretch {
                voice_id,
                options,
                prepared,
            } => self.set_voice_time_stretch(voice_id, options, prepared),
            AudioCommand::TransitionGroup(group) => self.install_transition(group),
            AudioCommand::PlayGroup(mut group) => {
                for slot in &mut group.commands {
                    let command = slot.take().expect("validated group start");
                    let id = match &command {
                        AudioCommand::PlayVoice { voice_id, .. }
                        | AudioCommand::PlayStream { voice_id, .. }
                        | AudioCommand::PlayGranular { voice_id, .. }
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
            command @ (AudioCommand::PlaySourceGraph { .. }
            | AudioCommand::ReplaceSourceGraph { .. }
            | AudioCommand::PlayOscillator { .. }
            | AudioCommand::SetOscillator { .. }
            | AudioCommand::ResetOscillatorPhase { .. }
            | AudioCommand::PlayGranular { .. }
            | AudioCommand::SetGranular { .. }
            | AudioCommand::SeekGranular { .. }) => self.apply_generator_command(command),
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
            AudioCommand::KeyOffVoice { voice_id } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.key_off();
                }
            }
            AudioCommand::StopVoice { voice_id, fade } => {
                let sample = self.clock.current_samples();
                self.stop_voice(voice_id, fade, sample);
            }
            AudioCommand::StopVoiceAt { voice_id, at, fade } => {
                self.stop_voice_at(voice_id, at, fade);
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
            command @ (AudioCommand::SetVoiceTapeSpeed { .. }
            | AudioCommand::SetVoiceDucking { .. }
            | AudioCommand::SetVoiceModulator { .. }
            | AudioCommand::ControlVoiceModulator { .. }
            | AudioCommand::SetBusModulator { .. }
            | AudioCommand::ControlBusModulator { .. }) => self.apply_modulation_command(command),
            AudioCommand::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            } => {
                let max_playback_rate = self.render_limits.max_playback_rate;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.playback_rate = clamp_playback_rate(playback_rate, max_playback_rate);
                }
            }
            command @ (AudioCommand::SetAutomation { .. }
            | AudioCommand::SetVoiceSend { .. }
            | AudioCommand::SetReverbZones(_)
            | AudioCommand::SetVoiceReverbLevel { .. }
            | AudioCommand::SetBusSend { .. }) => self.apply_routing_command(command),
            AudioCommand::SetVoicePan { voice_id, pan } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.pan = sanitize_pan(pan);
                }
            }
            command @ (AudioCommand::SetVoicePosition { .. }
            | AudioCommand::SetVoiceCone { .. }
            | AudioCommand::SetVoiceOcclusion { .. }
            | AudioCommand::SetVoiceListenerOcclusion { .. }
            | AudioCommand::SetVoiceListenerOcclusions { .. }
            | AudioCommand::SetVoiceSpatial { .. }) => self.apply_spatial_command(command),
            AudioCommand::UpdateVoice {
                source_rotation,
                voice_id,
                listeners,
                volume,
                playback_rate,
                pan,
                spatial,
            } => {
                let max_playback_rate = self.render_limits.max_playback_rate;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    rotate_attached_soundfield(voice, source_rotation);
                    let volume = sanitize_volume(volume);
                    voice.listeners = listeners;
                    if voice.volume != volume {
                        voice.volume = volume;
                        voice.volume_fade = FadeState::new_instant(volume);
                    }
                    voice.playback_rate = clamp_playback_rate(playback_rate, max_playback_rate);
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
            AudioCommand::SetBusSnapshot { bus, mut mix } => {
                if mix.valid()
                    && let Some(bus) = self.find_bus_mut(bus)
                {
                    std::mem::swap(&mut bus.snapshot, &mut mix);
                }
                self.reclaimer.defer(Reclaim::SnapshotMix(mix));
            }
            command @ (AudioCommand::SetBusEffect { .. }
            | AudioCommand::SetBusEffectParam { .. }
            | AudioCommand::SetBusEffectBypass { .. }
            | AudioCommand::SetVoiceEffect { .. }
            | AudioCommand::SetVoiceEffectParam { .. }
            | AudioCommand::SetVoiceEffectBypass { .. }
            | AudioCommand::MoveEffect { .. }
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
            command @ (AudioCommand::SetListener { .. }
            | AudioCommand::SetVoiceListeners { .. }) => self.apply_listener_command(command),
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

/// Turns an attached soundfield with its source's validated rotation.
fn rotate_attached_soundfield(voice: &mut ActiveVoice, source_rotation: Option<glam::Quat>) {
    if let (Some(soundfield), Some(rotation)) = (&mut voice.ambisonic, source_rotation) {
        soundfield.source_rotation = crate::channels::ambisonics::normalize_rotation(rotation)
            .expect("validated source rotation");
    }
}

fn clamp_playback_rate(playback_rate: f32, max_playback_rate: f32) -> f32 {
    if playback_rate.is_finite() {
        playback_rate.clamp(MIN_PLAYBACK_RATE, max_playback_rate)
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
