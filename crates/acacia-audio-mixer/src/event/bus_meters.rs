use super::{ParameterDefinition, ParameterKind};
use acacia_audio_analysis::EnvelopeOptions;
use acacia_audio_core::{AudioError, validation::nested_field};
use serde::{Deserialize, Serialize};
/// Any nonzero rate: the table has none yet, and the option ranges do not use it.
const VALIDATION_RATE: u32 = 48_000;

/// One bus level feeding one global parameter, in dBFS and clamped to its range.
///
/// The meter reads the bus's envelope analyzer. A bus has one, so it takes one
/// meter, and a meter finding an envelope already running reads that one with
/// its ballistics instead of replacing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBusMeter {
    pub bus: String,
    pub parameter: String,
    /// Ballistics of the envelope the meter starts. They advance per sample, so
    /// the reading does not depend on block size.
    #[serde(default)]
    pub envelope: EnvelopeOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBusMeterInspection {
    pub bus: String,
    pub parameter: String,
    /// The latest reading before the parameter's range clamps it.
    pub level_db: Option<f32>,
    /// False while the meter reads an envelope something else started.
    pub started_envelope: bool,
    pub error: Option<String>,
}

pub fn validate_meters(
    meters: &[AudioBusMeter],
    parameters: &[ParameterDefinition],
) -> Result<(), AudioError> {
    for (index, meter) in meters.iter().enumerate() {
        let rejected = |field: &str, reason: String| {
            Err(AudioError::InvalidEvent(format!(
                "meters[{index}].{field}: {reason}"
            )))
        };
        if meter.bus.is_empty() {
            return rejected("bus", "must not be empty".into());
        }
        nested_field(
            &format!("meters[{index}]"),
            meter.envelope.validate(VALIDATION_RATE),
        )?;
        let name = &meter.parameter;
        let Some(parameter) = parameters.iter().find(|known| known.name == *name) else {
            return rejected(
                "parameter",
                format!(
                    "unknown parameter '{name}'; the table must declare it as a global parameter"
                ),
            );
        };
        if !matches!(parameter.kind, ParameterKind::Continuous { .. }) {
            return rejected(
                "parameter",
                format!("a meter writes decibels, so '{name}' must be continuous"),
            );
        }
        let earlier = &meters[..index];
        if earlier.iter().any(|other| other.bus == meter.bus) {
            return rejected(
                "bus",
                "a bus has one envelope analyzer, and another meter already reads it".into(),
            );
        }
        if earlier.iter().any(|other| other.parameter == *name) {
            return rejected(
                "parameter",
                "another meter already writes this parameter".into(),
            );
        }
    }
    Ok(())
}
