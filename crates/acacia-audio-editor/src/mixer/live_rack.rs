//! A rack on the game playing now. An effect is held by the handle the game gave
//! it, so an edit reaches that effect or is refused: when the game has replaced
//! it, the handle never quietly becomes the new one.

use acacia_audio::{
    AudioEffectInspection, AudioInspection, AudioLiveEdit, AudioProcessorsInspection,
    DspEffectConfig, EffectHandle, EffectTarget, VoiceId,
};
use acacia_audio_device::mixer::control::EffectLoadState;
use acacia_audio_mixer::event::automation::MASTER_BUS;

use super::console::MixSource;

use super::rack::{effect_kind, parameter_value};

/// Whose chain a live rack shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveTarget {
    Bus(String),
    Voice(VoiceId),
}

impl LiveTarget {
    /// A bus name, blank for Master, or `voice N`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::Bus(MASTER_BUS.to_string()));
        }
        match text.strip_prefix("voice ") {
            Some(voice) => voice
                .trim()
                .parse()
                .map(|voice| Self::Voice(VoiceId(voice)))
                .map_err(|_| format!("'{voice}' is not a voice number.")),
            None => Ok(Self::Bus(text.to_string())),
        }
    }

    pub fn chain<'a>(
        &self,
        mix: &'a AudioInspection,
    ) -> Result<&'a [AudioEffectInspection], String> {
        match self {
            Self::Bus(name) => mix
                .buses
                .iter()
                .find(|bus| bus.path == *name)
                .map(|bus| bus.effects.as_slice())
                .ok_or_else(|| format!("The game has no bus '{name}'.")),
            Self::Voice(voice) => mix
                .voices
                .iter()
                .find(|playing| playing.id == *voice)
                .map(|playing| playing.effects.as_slice())
                .ok_or_else(|| format!("The game has no voice {}.", voice.0)),
        }
    }

    fn effect_target(&self, mix: &AudioInspection) -> Result<EffectTarget, String> {
        match self {
            Self::Bus(name) => mix
                .buses
                .iter()
                .find(|bus| bus.path == *name)
                .map(|bus| EffectTarget::Bus(bus.id))
                .ok_or_else(|| format!("The game has no bus '{name}'.")),
            Self::Voice(voice) => Ok(EffectTarget::Voice(*voice)),
        }
    }
}

fn load_text(state: &EffectLoadState) -> String {
    match state {
        EffectLoadState::Ready => "ready".to_string(),
        EffectLoadState::NeedsImpulse => "needs an impulse response".to_string(),
        EffectLoadState::Loading => "loading".to_string(),
        EffectLoadState::Failed(reason) => format!("failed: {reason}"),
    }
}

/// A chain as the game plays it, in processing order.
pub fn live_chain_text(
    effects: &[AudioEffectInspection],
    selected: Option<EffectHandle>,
) -> String {
    if effects.is_empty() {
        return "No effects playing.".to_string();
    }
    let mut lines = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        let mark = if selected == Some(effect.handle) {
            "> "
        } else {
            ""
        };
        let bypass = if effect.bypass { ", bypassed" } else { "" };
        lines.push(format!(
            "{mark}{index}: {}{bypass}, {}, latency {} frames",
            effect.kind.name(),
            load_text(&effect.load_state),
            effect.latency_frames
        ));
        for parameter in &effect.parameters {
            lines.push(format!(
                "    {} = {:?}",
                parameter.descriptor.name, parameter.value
            ));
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
    selected: Option<EffectHandle>,
}

impl LiveRack {
    pub fn selected(&self) -> Option<EffectHandle> {
        self.selected
    }

    /// Hold the effect at `index` of the chain `target` plays now.
    pub fn select(
        &mut self,
        mix: &AudioInspection,
        target: &LiveTarget,
        index: usize,
    ) -> Result<(), String> {
        let chain = target.chain(mix)?;
        let effect = chain
            .get(index)
            .ok_or_else(|| format!("That chain plays no effect {index}."))?;
        self.selected = Some(effect.handle);
        Ok(())
    }

    fn held(&self) -> Result<EffectHandle, String> {
        self.selected
            .ok_or_else(|| "Select an effect of the game first.".to_string())
    }

    pub fn set_bypass(&self, source: &dyn MixSource, bypass: bool) -> Result<(), String> {
        source.send(AudioLiveEdit::EffectBypass {
            effect: self.held()?,
            bypass,
        })
    }

    pub fn move_to(&self, source: &dyn MixSource, position: usize) -> Result<(), String> {
        source.send(AudioLiveEdit::EffectMove {
            effect: self.held()?,
            position,
        })
    }

    pub fn remove(&mut self, source: &dyn MixSource) -> Result<(), String> {
        source.send(AudioLiveEdit::EffectRemove {
            effect: self.held()?,
        })?;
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
    ) -> Result<(), String> {
        let effect = self.held()?;
        let playing = mix
            .buses
            .iter()
            .flat_map(|bus| &bus.effects)
            .chain(mix.voices.iter().flat_map(|voice| &voice.effects))
            .find(|playing| playing.handle == effect)
            .ok_or("The game no longer plays the selected effect. Select again.")?;
        let index = playing
            .parameters
            .iter()
            .position(|parameter| parameter.descriptor.name == name)
            .ok_or_else(|| format!("{} has no parameter '{name}'.", playing.kind.name()))?;
        let value = parameter_value(&playing.parameters[index].descriptor, value)?;
        source.send(AudioLiveEdit::EffectParameter {
            effect,
            index,
            value,
        })
    }

    /// Add a `kind` effect to the chain `target` plays.
    pub fn add(
        source: &dyn MixSource,
        mix: &AudioInspection,
        target: &LiveTarget,
        kind: &str,
    ) -> Result<(), String> {
        let kind = effect_kind(kind)?;
        let mut effect = toml::Table::new();
        effect.insert("type".to_string(), kind.name().into());
        let config: DspEffectConfig = toml::Value::Table(effect)
            .try_into()
            .map_err(|error| format!("{} cannot start empty: {error}", kind.name()))?;
        source.send(AudioLiveEdit::EffectAdd {
            target: target.effect_target(mix)?,
            config,
        })
    }
}
