use acacia_binary::{Value, binary_value};
use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::Fade;
use crate::error::AudioError;
use crate::event::automation::Automation;
use crate::event::instrument::Instrument;
use crate::event::nested_field;
use crate::event::parameter::{BuiltinParameter, ParameterDefinition};
use crate::event::timeline::Timeline;

/// Which playing instance yields when an event is at `max_instances`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StealingMode {
    Oldest,
    Quietest,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEventDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listeners: Option<crate::ListenerSelection>,
    /// Initial independent tempo and transposition; nested quality is selected
    /// by the leaf event. Layered/scatterer scheduling stays on the DSP clock.
    #[serde(default)]
    pub time_stretch: crate::TimeStretchOptions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concurrency: Vec<String>,
    #[serde(default)]
    pub spatializer: Option<String>,
    pub name: String,
    pub bus: String,
    pub priority: u8,
    pub max_instances: u8,
    pub stealing: StealingMode,
    #[serde(deserialize_with = "deserialize_instrument")]
    pub instrument: Instrument,
    #[serde(default)]
    pub parameters: Vec<ParameterDefinition>,
    #[serde(default)]
    pub automation: Vec<Automation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modulators: Vec<crate::Modulator>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<crate::VoiceSend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<crate::EffectPreset>,
    #[serde(default)]
    pub timeline: Timeline,
    #[serde(default)]
    pub fade_in: Fade,
    #[serde(default)]
    pub fade_out: Fade,
}

impl Resource for AudioEventDefinition {}

impl Asset for AudioEventDefinition {
    const TYPE_NAME: &'static str = "acacia.audio.audioevent";
}

impl AudioEventDefinition {
    pub fn asset_references(&self) -> impl Iterator<Item = &str> {
        let single = match &self.instrument {
            Instrument::Single { clip } => Some(clip.as_str()),
            Instrument::Nested { event, .. } => Some(event.as_str()),
            Instrument::Snapshot { snapshot, .. } => Some(snapshot.as_str()),
            Instrument::Command { command } => command.event(),
            _ => None,
        };
        let clips = match &self.instrument {
            Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => {
                clips.as_slice()
            }
            _ => &[],
        };
        let layers = match &self.instrument {
            Instrument::Layered { layers } => layers.as_slice(),
            _ => &[],
        };
        single
            .into_iter()
            .chain(clips.iter().map(String::as_str))
            .chain(layers.iter().map(|layer| layer.clip.as_str()))
            .chain(
                self.timeline
                    .actions
                    .iter()
                    .filter_map(|action| action.command.event()),
            )
            .chain(self.timeline.transitions.iter().filter_map(|transition| {
                transition
                    .instrument
                    .as_ref()
                    .map(|instrument| instrument.clip.as_str())
            }))
            .chain(
                self.effects
                    .iter()
                    .filter_map(|effect| match &effect.effect {
                        #[cfg(feature = "convolution")]
                        crate::EffectDefinition::BuiltIn(
                            crate::DspEffectConfig::ConvolutionReverb { ir, .. },
                        ) => Some(ir.as_str()),
                        _ => None,
                    }),
            )
    }

    /// Asset references used by importers, including per-voice impulse responses.
    pub fn asset_references_mut(&mut self) -> Vec<&mut String> {
        #[allow(unused_mut)]
        let mut references: Vec<_> = match &mut self.instrument {
            Instrument::Layered { layers } => {
                layers.iter_mut().map(|layer| &mut layer.clip).collect()
            }
            Instrument::Single { clip } => vec![clip],
            Instrument::Nested { event, .. } => vec![event],
            Instrument::Snapshot { snapshot, .. } => vec![snapshot],
            Instrument::Command { command } => command.event_mut().into_iter().collect(),
            Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => {
                clips.iter_mut().collect()
            }
            Instrument::Programmer { .. } => Vec::new(),
        };
        references.extend(
            self.timeline
                .actions
                .iter_mut()
                .filter_map(|action| action.command.event_mut()),
        );
        references.extend(
            self.timeline
                .transitions
                .iter_mut()
                .filter_map(|transition| transition.instrument.as_mut())
                .map(|instrument| &mut instrument.clip),
        );
        #[cfg(feature = "convolution")]
        for effect in &mut self.effects {
            if let crate::EffectDefinition::BuiltIn(crate::DspEffectConfig::ConvolutionReverb {
                ir,
                ..
            }) = &mut effect.effect
                && !ir.is_empty()
            {
                references.push(ir);
            }
        }
        references
    }

    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let definition: Self = acacia_binary::from_value(value)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        definition.validate()?;
        Ok(definition)
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        nested_field(
            "time_stretch",
            super::time_stretch::validate(&self.instrument, self.time_stretch),
        )?;
        if self.concurrency.len() > 8 {
            return Err(AudioError::InvalidEvent(
                "an event can join at most eight concurrency groups".into(),
            ));
        }
        for (index, name) in self.concurrency.iter().enumerate() {
            super::concurrency::validate_name(name)?;
            if self.concurrency[..index].contains(name) {
                return Err(AudioError::InvalidEvent(
                    "duplicate concurrency group".into(),
                ));
            }
        }
        if self.name.is_empty() {
            return Err(AudioError::InvalidEvent(
                "name: must not be empty".to_string(),
            ));
        }
        if self.bus.is_empty() {
            return Err(AudioError::InvalidEvent(
                "bus: must not be empty".to_string(),
            ));
        }
        if self.max_instances == 0 {
            return Err(AudioError::InvalidEvent(
                "max_instances: must be at least 1".to_string(),
            ));
        }
        nested_field("fade_in", self.fade_in.validate())?;
        nested_field("fade_out", self.fade_out.validate())?;
        nested_field("instrument", self.instrument.validate())?;
        if matches!(
            self.instrument,
            Instrument::Nested { .. } | Instrument::Snapshot { .. } | Instrument::Command { .. }
        ) && (!self.effects.is_empty()
            || !self.sends.is_empty()
            || !self.modulators.is_empty()
            || self.timeline != Timeline::default())
        {
            return Err(AudioError::InvalidEvent(
                "nested, snapshot and command instruments cannot hold voice presets or timeline markers/regions"
                    .into(),
            ));
        }
        self.validate_parameters()?;
        self.validate_automation()?;
        if self.modulators.len() > crate::MAX_MODULATORS {
            return Err(AudioError::InvalidEvent(
                "modulators: at most eight slots are supported".into(),
            ));
        }
        for (index, modulator) in self.modulators.iter().enumerate() {
            nested_field(&format!("modulators[{index}]"), modulator.validate())?;
            if let crate::ModulationTarget::EffectParameter {
                slot,
                kind: crate::DspEffectKind::Custom,
                ..
            } = modulator.target
                && self
                    .effects
                    .get(slot)
                    .is_none_or(|effect| effect.effect.kind() != crate::DspEffectKind::Custom)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "modulators[{index}]: custom modulation requires a registered effect in its target slot"
                )));
            }
        }
        self.initial_sends()?;
        if self.effects.len() > crate::dsp::chain::MAX_EFFECTS {
            return Err(AudioError::InvalidEvent(
                "effects: at most eight slots are supported".into(),
            ));
        }
        for (index, effect) in self.effects.iter().enumerate() {
            nested_field(&format!("effects[{index}]"), effect.validate())?;
        }
        nested_field("timeline", self.timeline.validate())?;
        self.timeline.validate_transitions(self)
    }

    pub(super) fn initial_sends(
        &self,
    ) -> Result<[Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS], AudioError>
    {
        use crate::voice::routing::{MAX_VOICE_SENDS, update_send};
        if self.sends.len() > MAX_VOICE_SENDS {
            return Err(AudioError::InvalidEvent(
                "sends: at most eight routes are supported".into(),
            ));
        }
        let mut sends = [None; MAX_VOICE_SENDS];
        for (index, send) in self.sends.iter().enumerate() {
            nested_field(&format!("sends[{index}]"), update_send(&mut sends, *send))?;
        }
        Ok(sends)
    }

    fn validate_parameters(&self) -> Result<(), AudioError> {
        for (index, parameter) in self.parameters.iter().enumerate() {
            nested_field(&format!("parameters[{index}]"), parameter.validate())?;
            if self.parameters[..index]
                .iter()
                .any(|earlier| earlier.name == parameter.name)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "parameters[{index}].name: duplicate parameter '{}'",
                    parameter.name
                )));
            }
        }
        Ok(())
    }

    /// Every curve must drive a parameter the event defines or a built-in.
    /// An event parameter may shadow a built-in name.
    fn validate_automation(&self) -> Result<(), AudioError> {
        for (index, automation) in self.automation.iter().enumerate() {
            if automation.target == super::AutomationTarget::Transposition
                && matches!(
                    self.instrument,
                    Instrument::Command { .. } | Instrument::Snapshot { .. }
                )
            {
                return Err(AudioError::InvalidEvent(format!(
                    "automation[{index}].target: this instrument has no audio to transpose"
                )));
            }
            let name = automation.parameter.as_str();
            let defined = self
                .parameters
                .iter()
                .any(|parameter| parameter.name == name);
            if !defined && BuiltinParameter::from_name(name).is_err() {
                let builtins: Vec<&str> = BuiltinParameter::ALL
                    .into_iter()
                    .map(BuiltinParameter::name)
                    .collect();
                return Err(AudioError::InvalidEvent(format!(
                    "automation[{index}].parameter: unknown parameter '{name}'; it is neither \
                     defined by the event nor one of the built-ins {builtins:?}"
                )));
            }
        }
        Ok(())
    }
}

/// Wrap serde's own error so an unknown `type` tag names the field.
fn deserialize_instrument<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Instrument, D::Error> {
    Instrument::deserialize(deserializer)
        .map_err(|error| D::Error::custom(format!("instrument.type: {error}")))
}

pub struct AudioEventLoader;

impl AssetLoader for AudioEventLoader {
    type Asset = AudioEventDefinition;

    fn load(
        &self,
        bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<AudioEventDefinition, AssetError> {
        let value = binary_value::decode(bytes)?;
        AudioEventDefinition::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["audioevent"]
    }
}

#[cfg(test)]
#[path = "../tests/event/definition/mod.rs"]
mod tests;
