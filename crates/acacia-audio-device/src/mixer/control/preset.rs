use super::*;
use crate::preset::PreparedPreset;
use acacia_audio_mixer::dsp::chain::EffectChainInternal;
use acacia_audio_mixer::mixer::topology::preset::GraphLayoutPresetInternal;
use acacia_audio_mixer::preset::effect::EffectPresetInternal;
use acacia_audio_mixer::voice::modulation::ModulatorInternal;

#[cfg(feature = "convolution")]
#[cfg(feature = "test-support")]
pub mod loading;

#[cfg(feature = "convolution")]
#[cfg(not(feature = "test-support"))]
pub(super) mod loading;
test_access! {

pub(super) struct PresetApplication {
    prepared: PreparedPreset,
    retired_sends: DspBuffer<acacia_audio_mixer::clock::AutomationCurve>,
}
}

impl AudioMixer {
    #[cfg(feature = "ffi")]
    pub(crate) fn memory(&self) -> &acacia_audio_core::AudioMemory {
        &self.memory
    }

    pub fn apply_preset(
        &mut self,
        bus: BusId,
        preset: &acacia_audio_mixer::voice::preset::AudioPreset,
    ) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let prepared = PreparedPreset::new(
            preset,
            |_, effect| {
                let effect = effect.prepare(
                    self.processors(),
                    self.resources.limits,
                    self.resources.sample_rate,
                    &self.memory,
                )?;
                if let Some(key) = effect.effect().sidechain() {
                    self.bus_index(key)?;
                }
                Ok(effect)
            },
            &self.memory,
            |modulator| {
                modulator.validate_bus()?;
                if let acacia_audio_mixer::voice::modulation::ModulationTarget::SendLevel {
                    bus: target,
                    ..
                } = modulator.target
                {
                    self.bus_index(target)?;
                    if target == bus {
                        return Err(invalid(
                            "bus preset",
                            "send destination must differ from source",
                        ));
                    }
                }
                Ok(())
            },
            |sends| {
                let mut proposed = self.layout.copy(&self.memory)?;
                if proposed.replace_sends(bus, sends) {
                    Ok(())
                } else {
                    Err(invalid(
                        "bus preset",
                        "invalid send, routing cycle or capacity exhausted",
                    ))
                }
            },
        )?;
        let mut application = PresetApplication {
            prepared,
            retired_sends: DspBuffer::try_from_fn(self.layout.sends().len(), &self.memory, |_| {
                Ok(Default::default())
            })?,
        };
        #[cfg(feature = "convolution")]
        if crate::preset::needs_assets(preset) {
            self.buses[index].preset_load = loading::PresetLoad::new(
                application,
                preset,
                &self.buses[index],
                &self.banks,
                &self.memory,
            )?;
            return Ok(());
        }
        self.submit_preset(bus, &mut application)?;
        #[cfg(feature = "convolution")]
        self.complete_preset(index);
        #[cfg(not(feature = "convolution"))]
        let _ = index;
        Ok(())
    }

    pub fn preset_load_state(&self, bus: BusId) -> Option<&EffectLoadState> {
        let bus = self.bus(bus)?;
        #[cfg(feature = "convolution")]
        {
            Some(&bus.preset_load.state)
        }
        #[cfg(not(feature = "convolution"))]
        {
            let _ = bus;
            Some(&EffectLoadState::Ready)
        }
    }

    fn submit_preset(
        &mut self,
        bus: BusId,
        application: &mut PresetApplication,
    ) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let prepared = &mut application.prepared;
        let mut sends = [acacia_audio_mixer::voice::routing::VoiceSend {
            bus: BusId(0),
            level: 0.0,
            tap: acacia_audio_mixer::config::SendTap::PreFader,
        }; acacia_audio_mixer::voice::routing::MAX_VOICE_SENDS];
        let mut count = 0;
        for send in prepared.sends.iter().flatten() {
            sends[count] = *send;
            count += 1;
        }
        let mut proposed = self.layout.copy(&self.memory)?;
        if !proposed.replace_sends(bus, &sends[..count]) {
            return Err(invalid(
                "bus preset",
                "routing changed or send capacity exhausted",
            ));
        }
        for (slot, control) in prepared.controls.iter_mut().enumerate() {
            let Some(control) = control else { continue };
            let effect = prepared.chain.slots_mut()[slot]
                .as_mut()
                .expect("prepared preset effect");
            for (param, base) in control.values.iter().enumerate() {
                let Some(base) = base.float() else { continue };
                let value = self.snapshot_effect_value(bus, slot, param, base);
                if !effect.set_param(param, value.into()) {
                    return Err(invalid("bus preset", "effect rejected snapshot parameter"));
                }
                control.snapshot_values[param] = (value != base).then(|| {
                    effect
                        .effect()
                        .param(param)
                        .and_then(|v| v.float())
                        .unwrap_or(value)
                });
            }
        }
        let order = prepared.chain.order();
        let command = AudioCommand::SetBusPreset {
            bus,
            effects: std::mem::take(&mut prepared.chain),
            sends: prepared.sends,
            modulators: prepared.modulators,
            retired_sends: std::mem::take(&mut application.retired_sends),
        };
        if let Err(command) = self.sender.try_send(command) {
            let AudioCommand::SetBusPreset {
                effects,
                retired_sends,
                ..
            } = command
            else {
                unreachable!("refused command preserves payload")
            };
            prepared.chain = effects;
            application.retired_sends = retired_sends;
            return Err(AudioError::CommandQueueFull);
        }
        for (slot, (before, after)) in self
            .layout
            .sends()
            .iter()
            .zip(proposed.sends().iter())
            .enumerate()
        {
            if !acacia_audio_mixer::mixer::topology::preset::same_send(*before, *after) {
                self.send_automation[slot] = Default::default();
            }
        }
        self.layout = proposed;
        let target = &mut self.buses[index];
        target.effects = std::mem::take(&mut prepared.controls);
        target.effect_order = order;
        target.modulators = prepared
            .modulators
            .map(|m| m.map(acacia_audio_mixer::voice::modulation::control::ModulatorSlot::new));
        Ok(())
    }

    #[cfg(feature = "convolution")]
    fn complete_preset(&mut self, index: usize) {
        self.buses[index].preset_load = Default::default();
        let bus = self.buses[index].id;
        self.pending_impulses.retain(|(id, _), _| *id != bus.0);
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/preset.rs"]
pub(crate) mod tests;
