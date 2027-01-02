//! A rack on the game playing now. An effect is held by the handle the game gave
//! it, so an edit reaches that effect or is refused: when the game has replaced
//! it, the handle never quietly becomes the new one.

use acacia_audio::engine::RawId as _;
use acacia_audio::{
    AudioEffect, AudioEffectConfig, AudioEffectInspection, AudioEffectTargetKind, AudioInspection, AudioLiveEdit,
    AudioProcessorsInspection, AudioVoiceId,
};
use acacia_audio_mixer::event::automation::MASTER_BUS;
use acacia_audio_mixer_control::control::AudioEffectLoadState;

use super::console::MixSource;
use super::error::LiveMixError;
use super::rack::{effect_kind, parameter_value};

/// Whose chain a live rack shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveTarget {
    Bus(String),
    Voice(AudioVoiceId),
}

impl LiveTarget {
    /// A bus name, blank for Master, or `voice N`.
    pub fn parse(text: &str) -> Result<Self, LiveMixError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::Bus(MASTER_BUS.to_string()));
        }
        match text.strip_prefix("voice ") {
            Some(voice) => voice
                .trim()
                .parse()
                .map(|voice| Self::Voice(AudioVoiceId::from_raw(voice)))
                .map_err(|source| LiveMixError::InvalidVoiceNumber {
                    value: voice.to_owned(),
                    source,
                }),
            None => Ok(Self::Bus(text.to_string())),
        }
    }

    pub fn chain<'a>(&self, mix: &'a AudioInspection) -> Result<&'a [AudioEffectInspection], LiveMixError> {
        match self {
            Self::Bus(name) => mix
                .buses
                .iter()
                .find(|bus| bus.path == *name)
                .map(|bus| bus.effects.as_slice())
                .ok_or_else(|| LiveMixError::MissingBus { bus: name.clone() }),
            Self::Voice(voice) => mix
                .voices
                .iter()
                .find(|playing| playing.id == *voice)
                .map(|playing| playing.effects.as_slice())
                .ok_or(LiveMixError::MissingVoice { voice: *voice }),
        }
    }

    fn effect_target(&self, mix: &AudioInspection) -> Result<AudioEffectTargetKind, LiveMixError> {
        match self {
            Self::Bus(name) => mix
                .buses
                .iter()
                .find(|bus| bus.path == *name)
                .map(|bus| AudioEffectTargetKind::Bus(bus.id))
                .ok_or_else(|| LiveMixError::MissingBus { bus: name.clone() }),
            Self::Voice(voice) => Ok(AudioEffectTargetKind::Voice(*voice)),
        }
    }
}

fn load_text(state: &AudioEffectLoadState) -> String {
    match state {
        AudioEffectLoadState::Ready => "ready".to_string(),
        AudioEffectLoadState::NeedsImpulse => "needs an impulse response".to_string(),
        AudioEffectLoadState::Loading => "loading".to_string(),
        AudioEffectLoadState::Failed(reason) => format!("failed: {reason}"),
        _ => "unavailable".to_string(),
    }
}

/// A chain as the game plays it, in processing order.
pub fn live_chain_text(effects: &[AudioEffectInspection], selected: Option<AudioEffect>) -> String {
    if effects.is_empty() {
        return "No effects playing.".to_string();
    }
    let mut lines = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        let mark = if selected == Some(effect.handle) { "> " } else { "" };
        let bypass = if effect.bypass { ", bypassed" } else { "" };
        lines.push(format!(
            "{mark}{index}: {}{bypass}, {}, latency {} frames",
            acacia_audio_effects::engine::effect_name(effect.kind),
            load_text(&effect.load_state),
            effect.latency_frames
        ));
        for parameter in &effect.parameters {
            lines.push(format!("    {} = {:?}", parameter.descriptor.name, parameter.value));
        }
    }
    lines.join("\n")
}

/// What the game has registered, with each processor's faults.
pub fn processors_text(processors: Option<&AudioProcessorsInspection>) -> String {
    let Some(processors) = processors else {
        return "Processors not checked: no game answered.".to_string();
    };
    if processors.factories.is_empty() && processors.plugins.is_empty() {
        return "The game has no registered processors.".to_string();
    }
    let mut lines = Vec::new();
    for factory in &processors.factories {
        lines.push(format!(
            "{}: available, {:?}, live {}, faults {}",
            factory.name, factory.kind, factory.live_instances, factory.fault_count
        ));
    }
    for plugin in &processors.plugins {
        lines.push(format!(
            "Plugin {} at {}: {} processors",
            plugin.name,
            plugin.path,
            plugin.processors.len()
        ));
    }
    lines.join("\n")
}

/// What a rack holds of the game: the effect it has selected.
#[derive(Default)]
pub struct LiveRack {
    selected: Option<AudioEffect>,
}

impl LiveRack {
    pub fn selected(&self) -> Option<AudioEffect> {
        self.selected
    }

    /// Hold the effect at `index` of the chain `target` plays now.
    pub fn select(&mut self, mix: &AudioInspection, target: &LiveTarget, index: usize) -> Result<(), LiveMixError> {
        let chain = target.chain(mix)?;
        let effect = chain.get(index).ok_or(LiveMixError::MissingEffect { index })?;
        self.selected = Some(effect.handle);
        Ok(())
    }

    fn held(&self) -> Result<AudioEffect, LiveMixError> {
        self.selected.ok_or(LiveMixError::NoEffectSelected)
    }

    pub fn set_bypass(&self, source: &dyn MixSource, bypass: bool) -> Result<(), LiveMixError> {
        source.send(AudioLiveEdit::EffectBypass {
            effect: self.held()?,
            bypass,
        })
    }

    pub fn move_to(&self, source: &dyn MixSource, position: usize) -> Result<(), LiveMixError> {
        source.send(AudioLiveEdit::EffectMove {
            effect: self.held()?,
            position,
        })
    }

    pub fn remove(&mut self, source: &dyn MixSource) -> Result<(), LiveMixError> {
        source.send(AudioLiveEdit::EffectRemove { effect: self.held()? })?;
        self.selected = None;
        Ok(())
    }

    /// Set the descriptor `name` of the held effect, from what the game says it
    /// has. A value out of its range never goes.
    pub fn set_parameter(
        &self,
        source: &dyn MixSource,
        mix: &AudioInspection,
        name: &str,
        value: f64,
    ) -> Result<(), LiveMixError> {
        let effect = self.held()?;
        let playing = mix
            .buses
            .iter()
            .flat_map(|bus| &bus.effects)
            .chain(mix.voices.iter().flat_map(|voice| &voice.effects))
            .find(|playing| playing.handle == effect)
            .ok_or(LiveMixError::StaleEffectSelection)?;
        let index = playing
            .parameters
            .iter()
            .position(|parameter| parameter.descriptor.name == name)
            .ok_or_else(|| LiveMixError::MissingParameter {
                kind: acacia_audio_effects::engine::effect_name(playing.kind),
                name: name.to_owned(),
            })?;
        let value = parameter_value(&playing.parameters[index].descriptor, value)?;
        source.send(AudioLiveEdit::EffectParameter { effect, index, value })
    }

    /// Add a `kind` effect to the chain `target` plays.
    pub fn add(
        source: &dyn MixSource,
        mix: &AudioInspection,
        target: &LiveTarget,
        kind: &str,
    ) -> Result<(), LiveMixError> {
        let kind = effect_kind(kind)?;
        let mut effect = toml::Table::new();
        effect.insert(
            "type".to_string(),
            acacia_audio_effects::engine::effect_name(kind).into(),
        );
        let config: AudioEffectConfig =
            toml::Value::Table(effect)
                .try_into()
                .map_err(|source| LiveMixError::EffectInitFailed {
                    kind: acacia_audio_effects::engine::effect_name(kind),
                    source,
                })?;
        source.send(AudioLiveEdit::EffectAdd {
            target: target.effect_target(mix)?,
            config,
        })
    }
}
