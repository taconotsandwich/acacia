use super::*;
use crate::AudioCommand;

impl MixerEngine {
    pub(super) fn apply_effect_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetVoicePreset {
                volume_modulators,
                voice_id,
                effects,
                sends,
            } => {
                let retired = if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.volume_modulators = volume_modulators
                        .map(|m| m.map(crate::voice::modulation::ModulatorState::new));
                    if voice.key_off {
                        voice.key_off();
                    }
                    voice.sends = sends;
                    if let Some(monitor) = &voice.monitor {
                        for cost in monitor.effect_meters() {
                            cost.reset();
                        }
                    }
                    std::mem::replace(&mut voice.effects, effects)
                } else {
                    effects
                };
                self.reclaimer.defer(Reclaim::Effects(retired));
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
                    std::mem::replace(&mut voice.effects.slots[slot], effect)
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
                value,
            } => {
                if let Some(effect) = self
                    .graph
                    .find_bus_mut(bus)
                    .and_then(|bus| bus.effects.slots.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    effect.set_param(index, value);
                }
            }
            AudioCommand::SetVoiceEffectParam {
                voice_id,
                slot,
                index,
                value,
            } => {
                if let Some(effect) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.effects.slots.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    effect.set_param(index, value);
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
