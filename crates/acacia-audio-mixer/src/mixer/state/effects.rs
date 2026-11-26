use super::*;
use crate::AudioCommand;
use crate::dsp::chain::EffectChainInternal;
use acacia_audio_effects::PreparedDspValueInternal;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;

#[path = "bus_preset.rs"]
#[cfg(feature = "test-support")]
pub mod bus_preset;
#[path = "bus_preset.rs"]
#[cfg(not(feature = "test-support"))]
mod bus_preset;

impl MixerEngine {
    pub(super) fn apply_effect_command(&mut self, command: AudioCommand) {
        match command {
            command @ AudioCommand::SetBusPreset { .. } => self.apply_bus_preset(command),
            AudioCommand::SetEffectSidechain { target, slot, key } => {
                let chain = match target {
                    acacia_audio_clock::EffectTarget::Voice(voice) => {
                        self.voice_mut(&voice).map(|v| &mut v.effects)
                    }
                    acacia_audio_clock::EffectTarget::Bus(bus) => {
                        self.graph.find_bus_mut(bus).map(|b| &mut b.effects)
                    }
                };
                if let Some(effect) = chain
                    .and_then(|chain| chain.slots.get_mut(slot))
                    .and_then(Option::as_mut)
                {
                    effect.processor.set_sidechain(key);
                }
            }
            AudioCommand::MoveEffect {
                target,
                slot,
                position,
            } => {
                let chain = match target {
                    acacia_audio_clock::EffectTarget::Voice(voice) => {
                        self.voice_mut(&voice).map(|v| &mut v.effects)
                    }
                    acacia_audio_clock::EffectTarget::Bus(bus) => {
                        self.graph.find_bus_mut(bus).map(|b| &mut b.effects)
                    }
                };
                if let Some(chain) = chain {
                    let _ = chain.order.move_to(slot, position);
                }
            }
            AudioCommand::SetVoicePreset {
                mut time_stretch,
                modulators,
                voice_id,
                effects,
                sends,
            } => {
                let mut retired_sends = Default::default();
                let retired = if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.install_time_stretch(&mut time_stretch);
                    voice.preset_pending = false;
                    if let Some(monitor) = &voice.monitor {
                        monitor.set_preset_ready(true);
                    }
                    voice.modulators = modulators
                        .map(|m| m.map(acacia_audio_voice::voice::modulation::ModulatorState::new));
                    if voice.key_off {
                        voice.key_off();
                    }
                    let automation = acacia_audio_voice::voice::routing::remap_send_values(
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
                    let retired = std::mem::replace(&mut voice.effects, effects);
                    voice.effects.sync_modulation(&voice.modulators);
                    retired
                } else {
                    effects
                };
                self.reclaimer.defer(Reclaim::VoicePreset {
                    effects: retired,
                    send_automation: retired_sends,
                });
                if let Some(retired) = time_stretch {
                    self.reclaimer.defer(Reclaim::TimeStretch(retired));
                }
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
                    .filter(|_| slot < acacia_audio_effects::MAX_EFFECTS)
                {
                    bus.effects.bypass[slot] = bypass;
                    bus.meter.effects[slot].reset();
                    bus.effects
                        .retire_modulators(slot, effect.as_ref(), &mut bus.modulators);
                    let retired = bus.effects.install(slot, effect);
                    bus.effects.sync_modulation(&bus.modulators);
                    retired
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
                    .filter(|_| slot < acacia_audio_effects::MAX_EFFECTS)
                {
                    voice.effects.bypass[slot] = bypass;
                    voice
                        .effects
                        .retire_modulators(slot, effect.as_ref(), &mut voice.modulators);
                    if let Some(monitor) = &voice.monitor {
                        monitor.effect_meters()[slot].reset();
                    }
                    let retired = voice.effects.install(slot, effect);
                    voice.effects.sync_modulation(&voice.modulators);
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
                if value.owns_data() {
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
                    voice.effects.set_param(slot, index, value.borrowed());
                }
                if value.owns_data() {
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
