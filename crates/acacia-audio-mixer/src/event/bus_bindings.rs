use super::bus_meters::{AudioBusMeter, validate_meters};
use super::{Automation, ParameterDefinition, ParameterFlags};
use acacia_audio_core::{AudioError, validation::nested_field};
use serde::{Deserialize, Serialize};
/// Project table binding global parameters to bus state.
///
/// Bus state is shared by every instance, so one project-level writer owns each
/// target and the value follows its parameter with no event playing. The table
/// declares the parameters it reads, and an event declaring the same name with
/// the same definition shares the row. Its meters run first each frame, so a
/// binding follows a metered parameter in the same frame.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioBusBindings {
    pub parameters: Vec<ParameterDefinition>,
    pub bindings: Vec<Automation>,
    pub meters: Vec<AudioBusMeter>,
}

impl AudioBusBindings {
    pub fn validate(&self) -> Result<(), AudioError> {
        for (index, parameter) in self.parameters.iter().enumerate() {
            nested_field(&format!("parameters[{index}]"), parameter.validate())?;
            if !parameter.flags.contains(ParameterFlags::GLOBAL) {
                return Err(AudioError::InvalidEvent(format!(
                    "parameters[{index}].flags: bus state is shared by every instance, so a bus \
                     binding must read a global parameter"
                )));
            }
            if self.parameters[..index]
                .iter()
                .any(|earlier| earlier.name == parameter.name)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "parameters[{index}].name: '{}' is declared twice",
                    parameter.name
                )));
            }
        }
        for (index, binding) in self.bindings.iter().enumerate() {
            nested_field(
                &format!("bindings[{index}].target"),
                binding.target.validate_bus(),
            )?;
            let name = &binding.parameter;
            if !self.parameters.iter().any(|known| known.name == *name) {
                return Err(AudioError::InvalidEvent(format!(
                    "bindings[{index}].parameter: unknown parameter '{name}'; the table must \
                     declare it as a global parameter"
                )));
            }
            if self.bindings[..index]
                .iter()
                .any(|earlier| earlier.target == binding.target)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "bindings[{index}].target: another binding already writes this target"
                )));
            }
        }
        validate_meters(&self.meters, &self.parameters)
    }
}
