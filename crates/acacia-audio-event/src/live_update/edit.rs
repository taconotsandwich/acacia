use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::BeatClock;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use serde::{Deserialize, Serialize};

use crate::AudioEvents;
use acacia_audio_clock::{AudioEffect, AudioEffectTargetKind, Quantization};
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioBusId, AudioError, AudioVcaId, AudioVoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectParameterValue};
use acacia_audio_source_graph::AudioGraphValue;

mod delivery;
mod mix;
mod music;
mod output;
mod reflect;
mod sync;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioLiveEdit {
    /// Prepare and replace a graph through the normal source graph path.
    /// Clip and impulse references resolve against the runtime's loaded banks.
    GraphDefinition {
        voice: AudioVoiceId,
        graph_id: u64,
        definition: Box<acacia_audio_device::source_graph::AudioSourceGraphDefinition>,
        options: acacia_audio_source_graph::AudioSourceGraphOptions,
        at: u64,
        fade: AudioFade,
    },
    MasterVolume {
        volume: f32,
    },
    ClockPause {
        paused: bool,
    },
    VoiceVolume {
        voice: AudioVoiceId,
        volume: f32,
        fade: AudioFade,
    },
    VoiceRate {
        voice: AudioVoiceId,
        playback_rate: f32,
    },
    VoicePan {
        voice: AudioVoiceId,
        pan: f32,
    },
    VoicePause {
        voice: AudioVoiceId,
        paused: bool,
    },
    VoiceStop {
        voice: AudioVoiceId,
        fade: AudioFade,
    },
    VoiceSeek {
        voice: AudioVoiceId,
        seconds: f32,
    },
    VoiceLoop {
        voice: AudioVoiceId,
        looping: bool,
    },
    VoiceKeyOff {
        voice: AudioVoiceId,
    },
    BusVolume {
        bus: AudioBusId,
        volume: f32,
        fade: AudioFade,
    },
    BusMute {
        bus: AudioBusId,
        muted: bool,
    },
    BusSolo {
        bus: AudioBusId,
        soloed: bool,
    },
    BusPause {
        bus: AudioBusId,
        paused: bool,
    },
    BusSend {
        source: AudioBusId,
        target: AudioBusId,
        level: f32,
        tap: AudioSendTap,
    },
    VcaVolume {
        vca: AudioVcaId,
        volume: f32,
        fade: AudioFade,
    },
    EffectParameter {
        effect: AudioEffect,
        index: usize,
        value: AudioEffectParameterValue<'static>,
    },
    EffectBypass {
        effect: AudioEffect,
        bypass: bool,
    },
    EffectMove {
        effect: AudioEffect,
        position: usize,
    },
    EffectRemove {
        effect: AudioEffect,
    },
    EffectAdd {
        target: AudioEffectTargetKind,
        config: AudioEffectConfig,
    },
    EventStart {
        event: AudioEventId,
        quantization: Quantization,
    },
    EventStop {
        event: AudioEventId,
        fade: AudioFade,
    },
    EventVolume {
        event: AudioEventId,
        volume: f32,
    },
    EventRate {
        event: AudioEventId,
        playback_rate: f32,
    },
    EventPause {
        event: AudioEventId,
        paused: bool,
    },
    EventSeek {
        event: AudioEventId,
        seconds: f64,
    },
    EventKeyOff {
        event: AudioEventId,
    },
    EventParameter {
        event: AudioEventId,
        name: String,
        value: f32,
    },
    EventLabel {
        event: AudioEventId,
        name: String,
        label: String,
    },
    GlobalParameter {
        name: String,
        value: f32,
    },
    Tempo {
        bpm: f64,
    },
    GraphValue {
        voice: AudioVoiceId,
        graph_id: u64,
        name: String,
        value: AudioGraphValue,
        at: u64,
    },
    GraphTrigger {
        voice: AudioVoiceId,
        graph_id: u64,
        name: String,
        at: u64,
    },
    Sync {
        edit: sync::SyncLiveEdit,
    },
    Mix {
        edit: mix::MixLiveEdit,
    },
    Reflect {
        edit: reflect::ReflectLiveEdit,
    },
    Music {
        edit: music::MusicLiveEdit,
    },
    Delivery {
        edit: delivery::DeliveryLiveEdit,
    },
    Output {
        edit: output::OutputLiveEdit,
    },
}

pub struct AudioLiveContext<'a> {
    pub audio: &'a mut AudioState,
    pub mixer: &'a mut AudioMixer,
    pub events: Option<&'a mut AudioEvents>,
    pub beat: Option<&'a mut BeatClock>,
    pub input: Option<&'a acacia_audio_io::AudioInput>,
    pub processors: Option<&'a acacia_audio_device::processor::AudioProcessors>,
    /// Who keeps this game's command captures, if anyone does.
    pub capture: Option<&'a mut (dyn AudioLiveCaptureHost + 'a)>,
}

/// Keeps a game's command captures, for the live edits that start and stop them.
pub trait AudioLiveCaptureHost {
    /// Refuses while a capture is running.
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError>;
    /// Close the running capture and keep its log. Refuses when none is running.
    fn stop(&mut self) -> Result<(), AudioError>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioLiveEditResult {
    Accepted,
    Effect { handle: AudioEffect },
}

impl AudioLiveContext<'_> {
    fn events(&mut self) -> Result<&mut AudioEvents, AudioError> {
        self.events
            .as_deref_mut()
            .ok_or_else(|| unavailable("event controller is unavailable"))
    }

    fn check_voice(&self, id: AudioVoiceId) -> Result<(), AudioError> {
        if self
            .audio
            .voice_monitor(id)
            .is_some_and(|monitor| !monitor.read().state.is_terminal())
        {
            Ok(())
        } else {
            Err(unavailable("voice is unknown or finished"))
        }
    }
}

impl AudioLiveEdit {
    pub fn apply(&self, context: &mut AudioLiveContext<'_>) -> Result<AudioLiveEditResult, AudioError> {
        self.validate(context)?;
        match self {
            Self::GraphDefinition {
                voice,
                graph_id,
                definition,
                options,
                at,
                fade,
            } => {
                context.audio.check_graph_replacement(*voice, *graph_id)?;
                let graph = definition.prepare(
                    &context.audio.memory(),
                    context
                        .processors
                        .map(|processors| processors as &dyn acacia_audio_source_graph::AudioEffectLookup),
                    context.audio.clock_handle().sample_rate(),
                    *options,
                    |key| {
                        context
                            .audio
                            .banks()
                            .resolve::<acacia_audio_core::AudioClip>(key)?
                            .ok()?
                            .get()
                    },
                )?;
                context
                    .audio
                    .replace_graph_edit(*voice, Some(*graph_id), &graph, *at, *fade)?;
            }
            Self::MasterVolume { volume } => context.audio.set_master_volume(*volume)?,
            Self::ClockPause { paused } => context.audio.set_paused(*paused)?,
            Self::VoiceVolume { voice, volume, fade } => context.audio.set_volume(*voice, *volume, *fade)?,
            Self::VoiceRate { voice, playback_rate } => context.audio.set_playback_rate(*voice, *playback_rate)?,
            Self::VoicePan { voice, pan } => context.audio.set_pan(*voice, *pan)?,
            Self::VoicePause { voice, paused } => {
                if *paused {
                    context.audio.pause(*voice)?
                } else {
                    context.audio.resume(*voice)?
                }
            }
            Self::VoiceStop { voice, fade } => context.audio.stop(*voice, *fade)?,
            Self::VoiceSeek { voice, seconds } => context.audio.seek(*voice, *seconds)?,
            Self::VoiceLoop { voice, looping } => context.audio.set_looping(*voice, *looping)?,
            Self::VoiceKeyOff { voice } => context.audio.key_off(*voice)?,
            Self::BusVolume { bus, volume, fade } => context.mixer.set_bus_volume(*bus, *volume, *fade)?,
            Self::BusMute { bus, muted } => context.mixer.set_bus_muted(*bus, *muted)?,
            Self::BusSolo { bus, soloed } => context.mixer.set_bus_soloed(*bus, *soloed)?,
            Self::BusPause { bus, paused } => context.mixer.set_bus_paused(*bus, *paused)?,
            Self::BusSend {
                source,
                target,
                level,
                tap,
            } => context.mixer.set_send(*source, *target, *level, *tap)?,
            Self::VcaVolume { vca, volume, fade } => context.mixer.set_vca_volume(*vca, *volume, *fade)?,
            Self::EffectParameter { .. }
            | Self::EffectBypass { .. }
            | Self::EffectMove { .. }
            | Self::EffectRemove { .. }
            | Self::EffectAdd { .. } => return self.apply_effect(context),
            Self::EventStart { .. }
            | Self::EventStop { .. }
            | Self::EventVolume { .. }
            | Self::EventRate { .. }
            | Self::EventPause { .. }
            | Self::EventSeek { .. }
            | Self::EventKeyOff { .. }
            | Self::EventParameter { .. }
            | Self::EventLabel { .. }
            | Self::GlobalParameter { .. } => return self.apply_event(context),
            Self::Tempo { bpm } => context
                .beat
                .as_deref_mut()
                .ok_or_else(|| unavailable("beat clock is unavailable"))?
                .set_bpm(*bpm)?,
            Self::GraphValue {
                voice,
                graph_id,
                name,
                value,
                at,
            } => context
                .audio
                .send_graph_edit(*voice, *graph_id, name, Some(*value), *at)?,
            Self::GraphTrigger {
                voice,
                graph_id,
                name,
                at,
            } => context.audio.send_graph_edit(*voice, *graph_id, name, None, *at)?,
            Self::Sync { edit } => return edit.apply(context),
            Self::Mix { edit } => return edit.apply(context),
            Self::Reflect { edit } => return edit.apply(context),
            Self::Music { edit } => return edit.apply(context),
            Self::Delivery { edit } => return edit.apply(context),
            Self::Output { edit } => return edit.apply(context),
        }
        Ok(AudioLiveEditResult::Accepted)
    }

    fn validate(&self, context: &AudioLiveContext<'_>) -> Result<(), AudioError> {
        match self {
            Self::VoiceVolume { fade, .. }
            | Self::VoiceStop { fade, .. }
            | Self::BusVolume { fade, .. }
            | Self::VcaVolume { fade, .. }
            | Self::EventStop { fade, .. }
            | Self::GraphDefinition { fade, .. } => fade.validate()?,
            _ => {}
        }
        match self {
            Self::VoiceVolume { voice, .. }
            | Self::VoiceRate { voice, .. }
            | Self::VoicePan { voice, .. }
            | Self::VoicePause { voice, .. }
            | Self::VoiceStop { voice, .. }
            | Self::VoiceSeek { voice, .. }
            | Self::VoiceLoop { voice, .. }
            | Self::VoiceKeyOff { voice }
            | Self::GraphValue { voice, .. }
            | Self::GraphTrigger { voice, .. }
            | Self::GraphDefinition { voice, .. } => context.check_voice(*voice)?,
            _ => {}
        }
        Ok(())
    }

    fn apply_event(&self, context: &mut AudioLiveContext<'_>) -> Result<AudioLiveEditResult, AudioError> {
        let events = context.events()?;
        match self {
            Self::EventStart { event, quantization } => events.start(*event, *quantization)?,
            Self::EventStop { event, fade } => events.stop(*event, *fade)?,
            Self::EventVolume { event, volume } => events.set_volume(*event, *volume)?,
            Self::EventRate { event, playback_rate } => events.set_playback_rate(*event, *playback_rate)?,
            Self::EventPause { event, paused } => {
                if *paused {
                    events.pause(*event)?
                } else {
                    events.resume(*event)?
                }
            }
            Self::EventSeek { event, seconds } => events.set_timeline_position(*event, *seconds)?,
            Self::EventKeyOff { event } => events.key_off(*event)?,
            Self::EventParameter { event, name, value } => events.set_parameter(*event, name, *value)?,
            Self::EventLabel { event, name, label } => events.set_parameter_label(*event, name, label)?,
            Self::GlobalParameter { name, value } => events.set_global_parameter(name, *value)?,
            _ => unreachable!("event edits are routed by apply"),
        }
        Ok(AudioLiveEditResult::Accepted)
    }

    fn apply_effect(&self, context: &mut AudioLiveContext<'_>) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::EffectParameter { effect, index, value } => match effect.target_kind() {
                AudioEffectTargetKind::Voice(_) => context.audio.set_effect_param(
                    *effect,
                    *index,
                    acacia_audio_effects::engine::borrowed_value(value),
                )?,
                AudioEffectTargetKind::Bus(_) => context.mixer.set_effect_param(
                    *effect,
                    *index,
                    acacia_audio_effects::engine::borrowed_value(value),
                )?,
            },
            Self::EffectBypass { effect, bypass } => match effect.target_kind() {
                AudioEffectTargetKind::Voice(_) => context.audio.set_effect_bypass(*effect, *bypass)?,
                AudioEffectTargetKind::Bus(_) => context.mixer.set_effect_bypass(*effect, *bypass)?,
            },
            Self::EffectMove { effect, position } => match effect.target_kind() {
                AudioEffectTargetKind::Voice(_) => context.audio.move_effect(*effect, *position)?,
                AudioEffectTargetKind::Bus(_) => context.mixer.move_effect(*effect, *position)?,
            },
            Self::EffectRemove { effect } => match effect.target_kind() {
                AudioEffectTargetKind::Voice(_) => context.audio.remove_effect(*effect)?,
                AudioEffectTargetKind::Bus(_) => context.mixer.remove_effect(*effect)?,
            },
            Self::EffectAdd { target, config } => {
                let handle = match *target {
                    AudioEffectTargetKind::Voice(voice) => context.audio.add_effect(voice, config)?,
                    AudioEffectTargetKind::Bus(bus) => context.mixer.add_effect(bus, config)?,
                };
                return Ok(AudioLiveEditResult::Effect { handle });
            }
            _ => unreachable!("effect edits are routed by apply"),
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}

fn unavailable(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "live update",
        reason,
    }
}
