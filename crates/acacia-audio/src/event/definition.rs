use acacia_binary::{binary_value, Value};
use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeShapeSpec {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    SCurve,
}

/// Authored fade; instances turn it into the mixer's fade when they start
/// or stop.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FadeSpec {
    pub seconds: f32,
    pub shape: FadeShapeSpec,
}

impl FadeSpec {
    fn validate(&self) -> Result<(), AudioError> {
        if !(self.seconds.is_finite() && self.seconds >= 0.0) {
            return Err(AudioError::InvalidEvent(format!(
                "seconds: {} must be finite and non-negative",
                self.seconds
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEventDefinition {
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
    #[serde(default)]
    pub timeline: Timeline,
    #[serde(default)]
    pub fade_in: FadeSpec,
    #[serde(default)]
    pub fade_out: FadeSpec,
}

impl Resource for AudioEventDefinition {}

impl Asset for AudioEventDefinition {
    const TYPE_NAME: &'static str = "acacia.audio.audioevent";
}

impl AudioEventDefinition {
    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let definition: Self = acacia_binary::from_value(value)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        definition.validate()?;
        Ok(definition)
    }

    pub fn validate(&self) -> Result<(), AudioError> {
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
        self.validate_parameters()?;
        self.validate_automation()?;
        nested_field("timeline", self.timeline.validate())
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
