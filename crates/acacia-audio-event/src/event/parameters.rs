use super::runtime::AudioEvents;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::parameter_value::{invalid, label_index};
use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::BuiltinParameter, event::parameter::ParameterKind,
};

pub(super) mod bus_bindings;
pub(super) mod bus_meters;
pub(super) mod owners;
pub(super) mod state_groups;

pub use bus_bindings::AudioBusBindingInspection;

pub use owners::{AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET};
pub use state_groups::AudioStateGroupInspection;

/// Game sync state of `AudioEvents`. It lives on the main thread, so the audio
/// thread and replay only ever see the commands it causes.
#[derive(Default)]
pub(super) struct GameSyncs {
    pub(super) owners: owners::OwnerTable,
    pub(super) state_groups: state_groups::StateGroupTable,
    pub(super) bus_bindings: bus_bindings::BusBindingTable,
}

impl AudioEvents {
    pub fn set_parameter(&mut self, id: AudioEventId, name: &str, value: f32) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        let (index, definition) = instance
            .parameter_definition(name)
            .ok_or_else(|| invalid("unknown or read-only parameter"))?;
        if definition.flags.contains(AudioEventParameterFlags::GLOBAL) {
            return self.set_global_parameter(name, value);
        }
        if definition.flags.contains(AudioEventParameterFlags::OWNER) {
            let owner = instance.concurrency_owner;
            return self.set_instance_owner_parameter(owner, name, value);
        }
        let definition = &instance.definition.parameters[index];
        instance.parameters[index].set(definition, value)
    }

    pub fn parameter(&self, id: AudioEventId, name: &str) -> Option<f32> {
        let instance = self.instance(id)?;
        self.parameter_for(instance, name)
    }

    pub(super) fn parameter_for(&self, instance: &super::EventInstance, name: &str) -> Option<f32> {
        if let Some((index, definition)) = instance.parameter_definition(name) {
            if definition.flags.contains(AudioEventParameterFlags::GLOBAL) {
                return self.global_parameter(name);
            }
            if definition.flags.contains(AudioEventParameterFlags::OWNER) {
                return self.instance_owner_parameter(instance, name);
            }
            return Some(instance.local_parameter(index));
        }
        BuiltinParameter::ALL
            .iter()
            .position(|p| p.name() == name)
            .map(|index| instance.builtins[index])
    }

    /// The value of an owner parameter as `instance` reads it: that of its owner,
    /// or the global one while no owner is set.
    pub(super) fn instance_owner_parameter(&self, instance: &super::EventInstance, name: &str) -> Option<f32> {
        match instance.concurrency_owner {
            Some(owner) => self.owner_parameter(owner, name),
            None => self.global_parameter(name),
        }
    }

    pub fn set_parameter_label(&mut self, id: AudioEventId, name: &str, label: &str) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        let (_, definition) = instance
            .parameter_definition(name)
            .ok_or_else(|| invalid("unknown parameter"))?;
        let index = label_index(&definition.kind, label)?;
        self.set_parameter(id, name, index)
    }

    pub fn parameter_label(&self, id: AudioEventId, name: &str) -> Option<&str> {
        let instance = self.instance(id)?;
        let (_, definition) = instance.parameter_definition(name)?;
        let ParameterKind::Labeled { labels, .. } = &definition.kind else {
            return None;
        };
        labels.get(self.parameter(id, name)? as usize).map(String::as_str)
    }

    pub fn set_parameter_velocity(
        &mut self,
        id: AudioEventId,
        name: &str,
        units_per_second: f32,
    ) -> Result<(), AudioError> {
        validate_velocity(units_per_second)?;
        let instance = self.instance_mut(id)?;
        let (index, definition) = instance
            .parameter_definition(name)
            .ok_or_else(|| invalid("unknown parameter"))?;
        if !definition.flags.contains(AudioEventParameterFlags::VELOCITY)
            || definition.flags.contains(AudioEventParameterFlags::READ_ONLY)
        {
            return Err(invalid("parameter velocity is not writable"));
        }
        if definition.flags.contains(AudioEventParameterFlags::GLOBAL) {
            return self.set_global_parameter_velocity(name, units_per_second);
        }
        if definition.flags.contains(AudioEventParameterFlags::OWNER) {
            let owner = instance.concurrency_owner;
            return self.set_instance_owner_velocity(owner, name, units_per_second);
        }
        instance.parameters[index].velocity = units_per_second;
        Ok(())
    }

    pub fn set_global_parameter(&mut self, name: &str, value: f32) -> Result<(), AudioError> {
        let global = self
            .globals
            .get_mut(name)
            .ok_or_else(|| invalid("unknown global parameter"))?;
        global.value.set(&global.definition, value)
    }
    pub fn global_parameter(&self, name: &str) -> Option<f32> {
        let global = self.globals.get(name)?;
        Some(global.value.read(&global.definition.kind))
    }
    pub fn set_global_parameter_velocity(&mut self, name: &str, units_per_second: f32) -> Result<(), AudioError> {
        validate_velocity(units_per_second)?;
        let global = self
            .globals
            .get_mut(name)
            .ok_or_else(|| invalid("unknown global parameter"))?;
        if !global.definition.flags.contains(AudioEventParameterFlags::VELOCITY)
            || global.definition.flags.contains(AudioEventParameterFlags::READ_ONLY)
        {
            return Err(invalid("parameter velocity is not writable"));
        }
        global.value.velocity = units_per_second;
        Ok(())
    }
}

fn validate_velocity(value: f32) -> Result<(), AudioError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(invalid("velocity must be finite and positive"))
    }
}

impl AudioEvents {
    /// Per-frame game sync work. Installed as a system by the audio plugin,
    /// ahead of `audio_event_update`, so events read this frame's values.
    pub fn update_game_syncs(
        &mut self,
        audio: &acacia_audio_device::AudioState,
        mixer: &mut acacia_audio_device::AudioMixer,
        mut resolve_snapshot: impl FnMut(
            &str,
        ) -> Result<
            acacia_loader::Handle<acacia_audio_mixer::event::snapshot::AudioSnapshot>,
            AudioError,
        >,
    ) {
        self.advance_owner_parameters();
        self.update_bus_bindings(mixer);
        let sample = audio.clock_handle().current_samples();
        let banks = audio.banks().clone();
        self.syncs.state_groups.update(sample, mixer, |path: &str| {
            banks.resolve(path).unwrap_or_else(|| resolve_snapshot(path))
        });
    }
}

#[cfg(test)]
#[path = "../tests/event/sync/mod.rs"]
pub(crate) mod sync_tests;
