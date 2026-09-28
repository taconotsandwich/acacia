use super::*;
use crate::AudioCommand;

impl MixerEngine {
    pub(super) fn apply_effect_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetVoicePreset {
                modulators,
                voice_id,
                effects,
                sends,
            } => {
                let mut retired_sends = Default::default();
                let retired = if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.modulators =
                        modulators.map(|m| m.map(crate::voice::modulation::ModulatorState::new));
                    if voice.key_off {
                        voice.key_off();
                    }
                    let automation = crate::voice::routing::remap_send_values(
                        &voice.sends,
                        &sends,
                        &mut voice.send_automation,
                    );
                    retired_sends = std::mem::replace(&mut voice.send_automation, automation);
                    voice.sends = sends;
                    if let Some(monitor) = &voice.monitor {
                        for cost in monitor.effect_meters() {
                            cost.reset();
                        }
                    }
                    voice.effect_modulation = Default::default();
                    let retired = std::mem::replace(&mut voice.effects, effects);
                    voice
                        .effect_modulation
                        .sync(&mut voice.effects, &voice.modulators);
                    retired
                } else {
                    effects
                };
                self.reclaimer.defer(Reclaim::VoicePreset {
                    effects: retired,
                    send_automation: retired_sends,
                });
            }
            AudioCommand::SetBusEffect {
                bus,
                slot,
                effect,
                bypass,
            } => {
                let retired = if let Some(bus) = self
                    .graph
                    .find_bus_mut(bus)
                    .filter(|_| slot < crate::dsp::chain::MAX_EFFECTS)
                {
                    bus.effects.bypass[slot] = bypass;
                    bus.meter.effects[slot].reset();
                    std::mem::replace(&mut bus.effects.slots[slot], effect)
                } else {
                    effect
                };
                if let Some(effect) = retired {
                    self.reclaimer.defer(Reclaim::Effect(effect));
                }
            }
            AudioCommand::SetVoiceEffect {
                voice_id,
                slot,
                effect,
                bypass,
            } => {
                let retired = if let Some(voice) = self
                    .voice_mut(&voice_id)
                    .filter(|_| slot < crate::dsp::chain::MAX_EFFECTS)
                {
                    voice.effects.bypass[slot] = bypass;
                    if let Some(monitor) = &voice.monitor {
                        monitor.effect_meters()[slot].reset();
                    }
                    voice.effect_modulation.forget_slot(slot);
                    let retired = std::mem::replace(&mut voice.effects.slots[slot], effect);
                    voice
                        .effect_modulation
                        .sync(&mut voice.effects, &voice.modulators);
                    retired
                } else {
                    effect
                };
                if let Some(effect) = retired {
                    self.reclaimer.defer(Reclaim::Effect(effect));
                }
            }
            AudioCommand::SetBusEffectParam {
                bus,
                slot,
                index,
                ref value,
            } => {
                if let Some(effect) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|bus| bus.effects.slots.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    effect.set_param(index, value.borrowed());
                }
                if matches!(value, crate::dsp::DspValue::Data(_)) {
                    self.reclaimer.defer(Reclaim::Command(command));
                }
            }
            AudioCommand::SetVoiceEffectParam {
                voice_id,
                slot,
                index,
                ref value,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.effect_modulation.set_param(
                        &mut voice.effects,
                        slot,
                        index,
                        value.borrowed(),
                    );
                }
                if matches!(value, crate::dsp::DspValue::Data(_)) {
                    self.reclaimer.defer(Reclaim::Command(command));
                }
            }
            AudioCommand::SetBusEffectBypass { bus, slot, bypass } => {
                if let Some(flag) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|bus| bus.effects.bypass.get_mut(slot))
                {
                    *flag = bypass;
                }
            }
            AudioCommand::SetVoiceEffectBypass {
                voice_id,
                slot,
                bypass,
            } => {
                if let Some(flag) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.effects.bypass.get_mut(slot))
                {
                    *flag = bypass;
                }
            }
            _ => unreachable!("effect command dispatch"),
        }
    }
}
