use super::*;
pub(crate) use crate::state::output::objects::NamedSpatializer;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use acacia_audio_clock::ports::ScheduleHost;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_midi::sampler::SamplerInternal;
use acacia_audio_mixer::channels::soundfield::PreparedAmbisonicControlInternal;
use acacia_audio_mixer::effects::chain::EffectChainInternal;
use acacia_audio_source_graph::engine::replacement::GraphVoiceInternal;
use acacia_audio_spatial::AudioSpatializer;
use acacia_audio_spatial::ListenerSelectionInternal;
use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use acacia_audio_voice::voice::modulation::ModulatorInternal;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use acacia_audio_voice::voice::pool::VoicePoolInternal;
use acacia_core::engine::ToScript;

pub(super) struct PreparedVoice {
    pub allocation: acacia_audio_voice::voice::pool::VoiceAllocation,
    pub tracked: TrackedVoice,
    pub tracked_source: Option<AudioSourceKey>,
    pub command: Option<AudioCommand>,
}

impl PreparedVoice {
    pub(super) fn preset_monitor(&self) -> Option<acacia_audio_voice::voice::monitor::AudioVoiceMonitor> {
        (!self.tracked.monitor.preset_ready()).then(|| self.tracked.monitor.clone())
    }

    pub(super) fn set_ducking(&mut self, ducking: acacia_audio_mixer::command::DuckingRamp) {
        match self.command.as_mut().expect("prepared start") {
            AudioCommand::PlayVoice { start, .. }
            | AudioCommand::PlayStream { start, .. }
            | AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlayMidi { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. }
            | AudioCommand::PlayOscillator { start, .. } => start.ducking = ducking,
            _ => unreachable!("prepared source command"),
        }
    }
}

impl AudioState {
    pub(super) fn prepare_source(
        &mut self,
        source: StartSource<'_>,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
        key_off: bool,
    ) -> Result<PreparedVoice, AudioError> {
        self.prepare_source_mode(source, options, key_off, false)
    }

    pub(super) fn prepare_source_mode(
        &mut self,
        source: StartSource<'_>,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
        key_off: bool,
        replacement: bool,
    ) -> Result<PreparedVoice, AudioError> {
        let preset_config = options.preset();
        let parameters = options.preset_parameters();
        let virtualization = options.virtualization();
        let options = options.borrow();
        let output_sample_rate = self.clock.sample_rate();
        source
            .validate(output_sample_rate, options)
            .inspect_err(|_| self.diagnostics.reject_voice())?;
        let (sample_rate, total_frames) = source.format(output_sample_rate);
        self.validate_mix_matrix(source.mix_channels(), options.mix_matrix.as_ref())?;
        let input_layout = match source {
            StartSource::Clip(clip) => clip.speaker_layout()?,
            _ => acacia_audio_core::AudioSpeakerLayout::for_channels(source.mix_channels())?,
        };
        let (mut position, tracked_source) = placement_details(options.placement);
        let pose = tracked_source.and_then(|key| self.source_poses.get(&key).copied());
        if let Some(pose) = pose {
            position = Some(pose.position);
        }
        let mut ambisonic = self.prepare_ambisonic(
            options.ambisonic.or_else(|| {
                source.clip().and_then(|clip| clip.ambisonic_format()).map(|format| {
                    acacia_audio_spatial::AudioAmbisonicOptions {
                        format,
                        ..Default::default()
                    }
                })
            }),
            source.mix_channels(),
        )?;
        if let (Some(soundfield), Some(pose)) = (&mut ambisonic, pose) {
            soundfield.set_source_rotation(pose.rotation);
        }
        if ambisonic.is_some() && (options.mix_matrix.is_some() || options.spatializer.is_some()) {
            return Err(acacia_audio_core::channels::invalid(
                "ambisonic playback owns channel decoding and cannot use a point spatializer or a custom mix matrix",
            ));
        }
        let default_mix_matrix = Some(self.default_mix_matrix(&input_layout)?);
        let mix_matrix = options
            .mix_matrix
            .as_ref()
            .map(|matrix| acacia_audio_core::PreparedMixMatrix::copy(matrix, &self.memory()))
            .transpose()?;
        let resample_history = acacia_audio_core::PreparedResampleHistory::new(source.mix_channels(), &self.memory())?;
        validate_options(options)?;
        let start_at = match (&options.start_at, options.quantize) {
            (Some(at), None) => {
                at.validate(self)?;
                Some(at.clone())
            }
            (None, None | Some(acacia_audio_clock::Quantization::Immediate)) => None,
            (None, Some(quantization)) => Some(self.clock.schedule_quantized(
                std::sync::Arc::clone(&self.clock),
                self.deadline_sink(),
                self.schedule_generation(),
                quantization,
            )?),
            (Some(_), Some(_)) => unreachable!("validate_options rejects start_at and quantize together"),
        };
        options.time_stretch.validate()?;
        let time_stretch_format = source.clip().map(|clip| (clip.sample_rate, clip.channels));
        let requires_transposition =
            preset_config.is_some_and(|preset| preset.modulators.iter().flatten().any(|m| m.transposes()));
        let time_stretch =
            self.prepare_time_stretch(options.time_stretch, time_stretch_format, requires_transposition)?;
        if options.marker_positions.len() > 4096
            || options
                .marker_positions
                .iter()
                .any(|position| !position.is_finite() || *position < 0.0)
        {
            return Err(AudioError::InvalidParameter {
                name: "marker positions",
                reason: "at most 4096 finite, non-negative positions are supported",
            });
        }
        let cue_markers = source
            .clip()
            .filter(|_| options.use_clip_markers && options.marker_positions.is_empty())
            .map(|clip| clip.cues());
        if cue_markers.is_some_and(|cues| cues.len() > 4096 || cues.iter().any(|cue| cue.frame > total_frames)) {
            return Err(AudioError::InvalidParameter {
                name: "clip cues",
                reason: "at most 4096 cues within the clip are supported",
            });
        }
        if position.is_some_and(|position| !position.is_finite()) {
            return Err(AudioError::InvalidParameter {
                name: "position",
                reason: "must be finite",
            });
        }
        let default_attenuation = acacia_audio_spatial::spatial::attenuation::AudioAttenuation::default();
        let attenuation = position.map(|_| options.attenuation.as_ref().unwrap_or(&default_attenuation));
        let (min_distance, max_distance, model) = attenuation
            .map(|attenuation| (attenuation.min_distance, attenuation.max_distance, &attenuation.model))
            .unwrap_or((
                1.0,
                100.0,
                &acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Linear,
            ));
        let attenuation_model = acacia_audio_spatial::spatial::PreparedAttenuation::copy(model, &self.memory())?;
        let spatial = position.map(|position| SpatialParams {
            position,
            velocity: Vec3::ZERO,
            min_distance,
            max_distance,
            attenuation_model: attenuation_model.clone(),
            cone: options.cone.map(|mut cone| {
                if let (Some(pose), Some(key)) = (pose, tracked_source) {
                    cone.forward = pose.forward(key.domain).to_script();
                }
                cone
            }),
            occlusion: options.occlusion,
        });
        let voice_position = position.unwrap_or(Vec3::ZERO);
        let playback_rate = options.playback_rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE);
        let mut start_frame = (f64::from(options.start_time) * f64::from(sample_rate)).round() as u64;
        let loop_region = options
            .loop_region
            .clone()
            .or_else(|| options.looping.then_some(0..total_frames));
        if let Some(region) = &loop_region {
            if region.start >= region.end
                || region.end > total_frames
                || region.end > u64::MAX / u64::from(source.clip().map_or(1, |clip| clip.channels))
            {
                return Err(AudioError::InvalidParameter {
                    name: "loop region",
                    reason: "must be a non-empty source-frame range within the clip",
                });
            }
            if start_frame >= region.end {
                start_frame = region.start + (start_frame - region.start) % (region.end - region.start);
            }
        }
        let voice = VirtualVoice {
            id: AudioVoiceId::from_raw(0),
            position: voice_position,
            velocity: Vec3::ZERO,
            volume: options.volume,
            playback_rate,
            pan: options.pan,
            priority: options.priority.value(),
            protected: options.concurrency.protected,
            min_distance,
            max_distance,
            attenuation_model,
            state: AudioPlaybackState::Playing,
            bus: options.bus,
            playback_position: start_frame,
        };
        let spatializer = if ambisonic.is_some() {
            None
        } else {
            self.spatializers.prepare(
                options.spatializer.as_ref().map(AudioSpatializer::name),
                output_sample_rate,
                &self.memory(),
            )?
        };
        let named_spatializer = options
            .spatializer
            .as_ref()
            .map(|spatializer| NamedSpatializer::new(spatializer.name(), &self.memory()))
            .transpose()?;
        let preset = self.prepare_voice_preset(
            preset_config.unwrap_or(&acacia_audio_voice::voice::preset::AudioPreset::default()),
            parameters,
        )?;
        #[cfg(feature = "convolution")]
        let (preset, pending_preset) = if preset_config.is_some_and(acacia_audio_mixer_control::preset::needs_assets) {
            (
                acacia_audio_mixer_control::preset::PreparedPreset::default(),
                Some(preset),
            )
        } else {
            (preset, None)
        };
        match source {
            StartSource::Clip(clip) | StartSource::Granular(clip, _) => self.banks.admit([clip])?,
            StartSource::Midi(bank, ..) => self.banks.admit(acacia_audio_midi::engine::bank_samples(bank))?,
            _ => {}
        }
        let start_seconds = start_frame as f64 / f64::from(sample_rate);
        let offset = if source.clip().is_some_and(|clip| {
            matches!(
                *acacia_audio_core::engine::clip_data(clip),
                AudioClipData::Streaming { .. }
            )
        }) && loop_region.is_none()
        {
            start_seconds
        } else {
            0.0
        };
        let monitor = match cue_markers {
            Some(cues) => acacia_audio_voice::voice::monitor::AudioVoiceMonitor::from_cues(
                cues,
                sample_rate,
                start_seconds,
                offset,
                &self.memory(),
            ),
            None => acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
                &options.marker_positions,
                sample_rate,
                start_seconds,
                offset,
                &self.memory(),
            ),
        }?;
        let allocation = self.voice_pool.allocate_reversible(voice).inspect_err(|_| {
            self.diagnostics.reject_voice();
        })?;
        let voice_id = allocation.id;
        let mut tracked = TrackedVoice {
            #[cfg(feature = "convolution")]
            preset_load: Default::default(),
            reverb_level: 1.0,
            position: std::sync::Mutex::new(position),
            geometry: None,
            listener_occlusion: Default::default(),
            ambisonic: ambisonic.as_ref().map(|value| std::sync::Mutex::new(value.options())),
            named_spatializer,
            mix_channels: source.mix_channels(),
            mix_matrix: mix_matrix.clone(),
            listeners: std::sync::atomic::AtomicU16::new(options.listeners.bits()),
            ducking: Default::default(),
            ducking_sent: 1.0,
            transition_source: None,
            time_stretch: options.time_stretch,
            time_stretch_format,
            time_stretch_prepared: time_stretch.is_some(),
            transpose_automation: Default::default(),
            graph: None,
            granular: None,
            midi: None,
            tape_speed: 1.0,
            modulators: preset
                .modulators
                .map(|value| value.map(acacia_audio_voice::voice::modulation::control::ModulatorSlot::new)),
            oscillator: source.oscillator(),
            automation: Default::default(),
            pcm: std::array::from_fn(|_| None),
            sends: preset.sends,
            effect_order: preset.chain.order(),
            effects: preset.controls,
            monitor: monitor.clone(),
            clip: source.clip().cloned(),
            looping: loop_region.is_some(),
            loop_region: loop_region.clone(),
        };
        #[cfg(feature = "convolution")]
        if let Some(prepared) = pending_preset {
            let application = crate::state::preset::PresetApplication {
                prepared,
                time_stretch: None,
            };
            let load = crate::state::preset::loading::PresetLoad::new(
                application,
                preset_config.expect("pending initial preset"),
                &tracked,
                true,
                self.banks(),
                &self.memory(),
            );
            match load {
                Ok(load) => {
                    tracked.preset_load = load;
                    monitor.set_preset_ready(false);
                }
                Err(error) => {
                    self.voice_pool.rollback(allocation);
                    return Err(error);
                }
            }
        }
        let start = VoiceStart {
            preset_pending: !monitor.preset_ready(),
            ambisonic,
            resample_history,
            mix_matrix: mix_matrix.clone(),
            default_mix_matrix,
            evicted_voice: allocation.evicted_voice(),
            time_stretch,
            ducking: acacia_audio_mixer::command::DuckingRamp::default(),
            key_off,
            modulators: preset.modulators,
            effects: preset.chain,
            sends: preset.sends,
            spatializer,
            listeners: options.listeners,
            monitor: Some(monitor),
            bus: options.bus,
            priority: options.priority.value(),
            protected: options.concurrency.protected,
            virtualization,
            start_at,
            start_frame,
            looping: loop_region.is_some(),
            loop_region,
            fade_in: options.fade_in,
            volume: options.volume,
            playback_rate,
            pan: options.pan,
            spatial,
        };
        let mut command = match self.play_command(source, voice_id, start, replacement) {
            Ok(command) => command,
            Err(error) => {
                self.voice_pool.rollback(allocation);
                return Err(error);
            }
        };
        if let AudioCommand::PlaySourceGraph { graph, .. } = &mut command {
            tracked.graph = graph.take_control().map(|control| {
                acacia_audio_source_graph::engine::replacement_control::VoiceGraphControl::new(
                    control,
                    graph.channels(),
                )
            });
        }
        if let AudioCommand::PlayGranular { granular, .. } = &command {
            tracked.granular = Some(super::super::granular::TrackedGranular {
                options: granular.options(),
                monitor: granular.monitor(),
                duration: granular.duration(),
            });
        }
        if let AudioCommand::PlayMidi { sampler, .. } = &command {
            tracked.midi = Some(super::super::midi::TrackedMidi {
                options: sampler.options(),
                monitor: sampler.monitor(),
                bank: match source {
                    StartSource::Midi(bank, ..) => bank.clone(),
                    _ => unreachable!(),
                },
                timeline: match source {
                    StartSource::Midi(_, timeline, _) => timeline.cloned(),
                    _ => unreachable!(),
                },
            });
        }
        Ok(PreparedVoice {
            allocation,
            tracked,
            tracked_source,
            command: Some(command),
        })
    }
}
