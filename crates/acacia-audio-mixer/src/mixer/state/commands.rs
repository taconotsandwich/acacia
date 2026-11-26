use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;

use super::*;
use crate::command::{AudioCommand, VoiceStart};
use acacia_audio_clock::FadeInternal;
use acacia_audio_voice::voice::monitor::PlaybackState;

use crate::mixer::reclaim::Reclaim;

use crate::mixer::voice_table::{ScheduledVoice, TableInsert};

use acacia_audio_capture_api::FadeState;

#[cfg(feature = "test-support")]
pub mod capture;
#[cfg(not(feature = "test-support"))]
mod capture;
#[cfg(feature = "test-support")]
pub mod generators;
#[cfg(not(feature = "test-support"))]
mod generators;
#[cfg(feature = "test-support")]
pub mod lane;
#[cfg(not(feature = "test-support"))]
mod lane;
#[cfg(feature = "test-support")]
pub mod limits;
#[cfg(not(feature = "test-support"))]
mod limits;
#[cfg(feature = "test-support")]
pub mod listeners;
#[cfg(not(feature = "test-support"))]
mod listeners;
#[cfg(feature = "test-support")]
pub mod modulation;
#[cfg(not(feature = "test-support"))]
mod modulation;
#[cfg(feature = "test-support")]
pub mod playback;
#[cfg(not(feature = "test-support"))]
mod playback;
#[cfg(feature = "test-support")]
pub mod routing;
#[cfg(not(feature = "test-support"))]
mod routing;
#[cfg(feature = "test-support")]
pub mod spatial;
#[cfg(not(feature = "test-support"))]
mod spatial;
#[cfg(feature = "test-support")]
pub mod start;
#[cfg(not(feature = "test-support"))]
mod start;
#[cfg(feature = "test-support")]
pub mod time_stretch;
#[cfg(not(feature = "test-support"))]
mod time_stretch;

const MIN_PLAYBACK_RATE: f32 = 1.0 / 16.0;

impl MixerEngine {
    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub fn apply_command(&mut self, mut command: AudioCommand) -> Result<(), AudioCommand> {
        if self.prepare_delivery_command(&command).is_err() {
            return Err(command);
        }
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
        self.command_position.dispatched();
        if self.command_exceeds_render_limits(&command) {
            if let AudioCommand::TransitionGroup(group) = &command
                && !group.overlap
            {
                let now = self.clock.current_samples();
                for &id in &group.old {
                    self.stop_voice(id, acacia_audio_clock::Fade::NONE, now);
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
            AudioCommand::Captured(_) => {
                unreachable!("capture envelopes are unwrapped before dispatch")
            }
            AudioCommand::SetAmbisonicRotation { voice_id, rotation } => {
                if let Some(voice) = self.voice_mut(&voice_id)
                    && let Some(ambisonic) = &mut voice.ambisonic
                {
                    ambisonic.options.rotation =
                        acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)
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
            command @ (AudioCommand::PlayGroup(_)
            | AudioCommand::PlayVoice { .. }
            | AudioCommand::PlayStream { .. }) => self.apply_start_command(command),
            command @ (AudioCommand::PlaySourceGraph { .. }
            | AudioCommand::ReplaceSourceGraph { .. }
            | AudioCommand::PlayOscillator { .. }
            | AudioCommand::SetOscillator { .. }
            | AudioCommand::ResetOscillatorPhase { .. }
            | AudioCommand::PlayGranular { .. }
            | AudioCommand::PlayMidi { .. }
            | AudioCommand::ReplaceMidi { .. }
            | AudioCommand::SendMidi { .. }
            | AudioCommand::ClearMidiMessages { .. }
            | AudioCommand::SetMidiLooping { .. }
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
            command @ (AudioCommand::KeyOffVoice { .. }
            | AudioCommand::StopVoice { .. }
            | AudioCommand::StopVoiceAt { .. }
            | AudioCommand::PauseVoice { .. }
            | AudioCommand::ResumeVoice { .. }
            | AudioCommand::SetVoiceVolume { .. }
            | AudioCommand::SetVoicePlaybackRate { .. }
            | AudioCommand::SeekVoice { .. }
            | AudioCommand::SetVoiceLoop { .. }
            | AudioCommand::ReplaceStream { .. }) => self.apply_playback_command(command),
            command @ (AudioCommand::SetVoiceTapeSpeed { .. }
            | AudioCommand::SetVoiceDucking { .. }
            | AudioCommand::SetVoiceModulator { .. }
            | AudioCommand::ControlVoiceModulator { .. }
            | AudioCommand::SetBusModulator { .. }
            | AudioCommand::ControlBusModulator { .. }) => self.apply_modulation_command(command),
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
            | AudioCommand::SetEffectSidechain { .. }
            | AudioCommand::SetVoicePreset { .. }
            | AudioCommand::SetBusPreset { .. }) => self.apply_effect_command(command),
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
            command @ (AudioCommand::Mix(_)
            | AudioCommand::Spatial(_)
            | AudioCommand::Reflect(_)
            | AudioCommand::Output(_)) => self.apply_lane_command(command),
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
        soundfield.source_rotation =
            acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)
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
