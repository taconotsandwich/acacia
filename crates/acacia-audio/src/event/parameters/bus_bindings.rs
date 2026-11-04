use serde::{Deserialize, Serialize};

use super::bus_meters::{AudioBusMeter, AudioBusMeterInspection, MeterRows, validate_meters};
use crate::config::SendTap;
use crate::event::globals::PreparedGlobals;
use crate::event::parameter_value::invalid;
use crate::event::runtime::AudioEvents;
use crate::event::{
    Automation, AutomationTarget, ParameterDefinition, ParameterFlags, nested_field,
};
use crate::{AudioError, AudioMixer, BusId, Fade};

/// A parameter step reaches a bus over this ramp, so moving a fader does not click.
const BUS_VOLUME_RAMP: Fade = Fade::linear(0.01);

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBusBindingInspection {
    pub parameter: String,
    pub target: AutomationTarget,
    /// The curve's output for the parameter's current value.
    pub value: Option<f32>,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
struct BindingRow {
    error: Option<String>,
    /// A send at level zero leaves the mixer, so its tap is kept here.
    tap: SendTap,
}

#[derive(Default)]
pub(in crate::event) struct BusBindingTable {
    table: AudioBusBindings,
    rows: Vec<BindingRow>,
    meters: MeterRows,
}

impl AudioEvents {
    /// Replaces the table. A bus that loses its binding keeps its last value, and
    /// the next tick stops the envelopes the old meters started.
    pub fn set_audio_bus_bindings(&mut self, table: AudioBusBindings) -> Result<(), AudioError> {
        table.validate()?;
        for parameter in &table.parameters {
            if self
                .globals
                .get(&parameter.name)
                .is_some_and(|global| global.definition != *parameter)
            {
                return Err(invalid("conflicting global parameter definitions"));
            }
        }
        PreparedGlobals::from_parameters(&self.globals, &table.parameters, &self.memory)?
            .install(&mut self.globals);
        let syncs = &mut self.syncs.bus_bindings;
        syncs.rows = vec![BindingRow::default(); table.bindings.len()];
        syncs
            .meters
            .replace(&syncs.table.meters, table.meters.len());
        syncs.table = table;
        Ok(())
    }

    pub fn audio_bus_bindings(&self) -> &AudioBusBindings {
        &self.syncs.bus_bindings.table
    }

    /// Why binding `index` cannot reach its target, `None` for an unknown index.
    pub fn audio_bus_binding_error(&self, index: usize) -> Option<Option<&str>> {
        self.syncs
            .bus_bindings
            .rows
            .get(index)
            .map(|row| row.error.as_deref())
    }

    /// Why meter `index` cannot read its bus, `None` for an unknown index.
    pub fn audio_bus_meter_error(&self, index: usize) -> Option<Option<&str>> {
        self.syncs.bus_bindings.meters.error(index)
    }

    pub fn audio_bus_meter_inspection(&self) -> Vec<AudioBusMeterInspection> {
        let syncs = &self.syncs.bus_bindings;
        syncs.meters.inspection(&syncs.table.meters)
    }

    pub fn audio_bus_binding_inspection(&self) -> Vec<AudioBusBindingInspection> {
        let table = &self.syncs.bus_bindings;
        table
            .table
            .bindings
            .iter()
            .zip(&table.rows)
            .map(|(binding, row)| AudioBusBindingInspection {
                parameter: binding.parameter.clone(),
                target: binding.target.clone(),
                value: self
                    .global_parameter(&binding.parameter)
                    .map(|value| binding.evaluate(value)),
                error: row.error.clone(),
            })
            .collect()
    }

    /// One pass over the table. A target already at its value costs no
    /// command, and a target it cannot reach reports and retries next tick.
    pub(super) fn update_bus_bindings(&mut self, mixer: &mut AudioMixer) {
        let BusBindingTable {
            table,
            rows,
            meters,
        } = &mut self.syncs.bus_bindings;
        meters.update(&table.meters, &mut self.globals, mixer);
        for (binding, row) in table.bindings.iter().zip(rows) {
            let value = self
                .globals
                .get(&binding.parameter)
                .map(|global| binding.evaluate(global.value.read(&global.definition.kind)));
            let result = value
                .ok_or_else(|| invalid("bus binding parameter is not registered"))
                .and_then(|value| write_target(&binding.target, value, &mut row.tap, mixer));
            row.error = result.err().map(|error| error.to_string());
        }
    }
}

fn find_bus(mixer: &AudioMixer, path: &str) -> Result<BusId, AudioError> {
    mixer
        .find_bus(path)
        .ok_or_else(|| AudioError::InvalidBus(path.to_owned()))
}

fn write_target(
    target: &AutomationTarget,
    value: f32,
    tap: &mut SendTap,
    mixer: &mut AudioMixer,
) -> Result<(), AudioError> {
    match target {
        AutomationTarget::BusVolume { bus } => {
            let bus = find_bus(mixer, bus)?;
            let value = value.max(0.0);
            if mixer.bus_volume(bus) != Some(value) {
                mixer.set_bus_volume(bus, value, BUS_VOLUME_RAMP)?;
            }
        }
        AutomationTarget::BusSendLevel { bus, target_bus } => {
            let source = find_bus(mixer, bus)?;
            let target = find_bus(mixer, target_bus)?;
            let value = value.max(0.0);
            let send = mixer.get_send(source, target);
            if let Some((_, live)) = send {
                *tap = live;
            }
            if send.map_or(0.0, |(level, _)| level) != value {
                mixer.set_send(source, target, value, *tap)?;
            }
        }
        AutomationTarget::BusEffectParam { bus, slot, index } => {
            let bus = find_bus(mixer, bus)?;
            let (slot, index) = (usize::from(*slot), usize::from(*index));
            let effect = mixer
                .bus(bus)
                .and_then(|info| info.effects.get(slot))
                .and_then(Option::as_ref)
                .ok_or(AudioError::InvalidParameter {
                    name: "effect",
                    reason: "bus binding target slot is empty",
                })?;
            // The mirror holds the clamped value, so compare against that.
            let wanted = effect.clamp_value(index, value.into())?.float();
            if effect.values.get(index).and_then(|value| value.float()) != wanted {
                let handle = mixer
                    .effect_handle(bus, slot)
                    .expect("the slot holds an effect");
                mixer.set_effect_param(handle, index, value)?;
            }
        }
        AutomationTarget::Volume
        | AutomationTarget::PlaybackRate
        | AutomationTarget::Transposition
        | AutomationTarget::EffectParam { .. }
        | AutomationTarget::SendLevel { .. }
        | AutomationTarget::LayerVolume { .. }
        | AutomationTarget::LayerPlaybackRate { .. } => {
            return Err(invalid("bus binding target is not a bus target"));
        }
    }
    Ok(())
}
