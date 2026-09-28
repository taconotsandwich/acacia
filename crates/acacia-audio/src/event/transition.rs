use super::{AudioEventDefinition, BuiltinParameter, Instrument, Timeline};
use crate::{AudioError, Fade, Quantization};
use serde::{Deserialize, Serialize};

/// An inclusive range on a local, global, or built-in event parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionCondition {
    pub parameter: String,
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TransitionLatePolicy {
    /// Keep the source playing until all destination streams are primed. When
    /// the deadline has passed, allow the full outgoing fade before the jump.
    #[default]
    WaitForReady = 0,
    /// Render the scheduled outgoing fade even if destination streams are late.
    /// The destination starts once ready, so late data can leave a silent gap.
    KeepDeadline = 1,
}

/// A named jump to a timeline marker. Conditions are sampled on event updates;
/// the fade and jump run on the DSP clock after all replacement clips are ready.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventTransition {
    pub name: String,
    pub destination: String,
    #[serde(default)]
    pub source_region: Option<String>,
    #[serde(default)]
    pub conditions: Vec<TransitionCondition>,
    /// Trigger on entering the region/condition match. A false match rearms it.
    #[serde(default)]
    pub automatic: bool,
    #[serde(default = "immediate")]
    pub quantization: Quantization,
    #[serde(default = "jump_fade")]
    pub fade: Fade,
    #[serde(default)]
    pub late_policy: TransitionLatePolicy,
}

fn immediate() -> Quantization {
    Quantization::Immediate
}
fn jump_fade() -> Fade {
    Fade::linear(0.002)
}

impl Timeline {
    pub(super) fn validate_transitions(
        &self,
        definition: &AudioEventDefinition,
    ) -> Result<(), AudioError> {
        let invalid =
            |message: String| AudioError::InvalidEvent(format!("timeline.transitions: {message}"));
        if self.transitions.len() > 64 {
            return Err(invalid("at most 64 transitions are supported".into()));
        }
        if !self.transitions.is_empty()
            && matches!(
                definition.instrument,
                Instrument::Scatterer { .. }
                    | Instrument::Nested { .. }
                    | Instrument::Snapshot { .. }
                    | Instrument::Command { .. }
            )
        {
            return Err(invalid("the instrument has no clip timeline".into()));
        }
        for (index, transition) in self.transitions.iter().enumerate() {
            if transition.name.is_empty()
                || self.transitions[..index]
                    .iter()
                    .any(|other| other.name == transition.name)
            {
                return Err(invalid(format!(
                    "[{index}].name must be nonempty and unique"
                )));
            }
            if transition.destination.is_empty()
                || self
                    .markers
                    .iter()
                    .filter(|marker| marker.name == transition.destination)
                    .count()
                    != 1
            {
                return Err(invalid(format!(
                    "[{index}].destination must name one unambiguous marker"
                )));
            }
            if transition.source_region.as_ref().is_some_and(|name| {
                name.is_empty()
                    || self
                        .regions
                        .iter()
                        .filter(|region| region.name == *name)
                        .count()
                        != 1
            }) {
                return Err(invalid(format!(
                    "[{index}].source_region must name one unambiguous region"
                )));
            }
            if matches!(
                transition.quantization,
                Quantization::NextBeatMultiple(0) | Quantization::NextNoteDivision(0)
            ) {
                return Err(invalid(format!(
                    "[{index}].quantization needs a nonzero multiple"
                )));
            }
            super::nested_field(
                &format!("timeline.transitions[{index}].fade"),
                transition.fade.validate(),
            )?;
            if transition.conditions.len() > 16 {
                return Err(invalid(format!(
                    "[{index}] allows at most sixteen conditions"
                )));
            }
            for condition in &transition.conditions {
                if !condition.min.is_finite()
                    || !condition.max.is_finite()
                    || condition.min > condition.max
                {
                    return Err(invalid(format!(
                        "[{index}] needs finite, ordered condition bounds"
                    )));
                }
                if !definition
                    .parameters
                    .iter()
                    .any(|parameter| parameter.name == condition.parameter)
                    && BuiltinParameter::from_name(&condition.parameter).is_err()
                {
                    return Err(invalid(format!(
                        "[{index}] has unknown parameter '{}'",
                        condition.parameter
                    )));
                }
            }
        }
        Ok(())
    }
}
