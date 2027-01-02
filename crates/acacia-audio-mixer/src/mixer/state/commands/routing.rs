use super::*;
use crate::mixer::topology::GraphRoutingInternal;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_effects::AudioEffectParameterIdInternal as _;

impl MixerEngine {
    pub(super) fn apply_routing_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetReverbSends(zones) => {
                let retired = std::mem::replace(&mut self.reverb_sends, zones);
                self.reclaimer.defer(Reclaim::ReverbSends(retired));
                self.publish_reverb_telemetry();
            }
            AudioCommand::SetVoiceReverbLevel { voice_id, level } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.reverb.level = level;
                }
            }
            AudioCommand::SetAutomation {
                target,
                mut curve,
                mut prepared,
            } => {
                let slot = match target {
                    AudioAutomationTarget::EffectParameter { effect, parameter } => {
                        let chain = match effect.target_kind() {
                            acacia_audio_clock::AudioEffectTargetKind::Voice(voice) => {
                                self.voice_mut(&voice).map(|voice| &mut voice.effects)
                            }
                            acacia_audio_clock::AudioEffectTargetKind::Bus(bus) => {
                                self.find_bus_mut(bus).map(|bus| &mut bus.effects)
                            }
                        };
                        if let Some(effect) = chain
                            .and_then(|chain| chain.slots.get_mut(effect.slot()))
                            .and_then(Option::as_mut)
                        {
                            effect.replace_automation(parameter.index(), &mut curve);
                        }
                        None
                    }
                    AudioAutomationTarget::VoiceGain(id) => self.voice_mut(&id).map(|voice| &mut voice.gain_automation),
                    AudioAutomationTarget::VoicePan(id) => self.voice_mut(&id).map(|voice| &mut voice.pan_automation),
                    AudioAutomationTarget::VoiceTransposition(id) => self.voice_mut(&id).map(|voice| {
                        voice.install_time_stretch(&mut prepared);
                        &mut voice.transpose_automation
                    }),
                    AudioAutomationTarget::BusGain(id) => self.find_bus_mut(id).map(|bus| &mut bus.gain_automation),
                    AudioAutomationTarget::VoiceSend { voice, bus, tap } => self.voice_mut(&voice).and_then(|voice| {
                        acacia_audio_voice::voice::routing::send_slot(&voice.sends, bus, tap)
                            .map(|slot| &mut voice.send_automation[slot])
                    }),
                    AudioAutomationTarget::BusSend {
                        source,
                        destination,
                        tap,
                    } => self
                        .graph
                        .layout
                        .send_index(source, destination, tap)
                        .map(|slot| &mut self.graph.send_automation[slot]),
                    _ => None,
                };
                if let Some(slot) = slot {
                    std::mem::swap(slot, &mut curve);
                }
                self.reclaimer.defer(Reclaim::AutomationCurve(curve));
                if let Some(retired) = prepared {
                    self.reclaimer.defer(Reclaim::TimeStretch(retired));
                }
            }
            AudioCommand::SetVoiceSend { voice_id, send } => {
                let mut retired = None;
                if self.graph.find_bus_mut(send.bus).is_some()
                    && let Some(voice) = self.voice_mut(&voice_id)
                {
                    let previous = acacia_audio_voice::voice::routing::send_slot(&voice.sends, send.bus, send.tap);
                    if acacia_audio_voice::voice::routing::update_send(&mut voice.sends, send).is_ok()
                        && send.level == 0.0
                    {
                        retired = previous.map(|slot| std::mem::take(&mut voice.send_automation[slot]));
                    }
                }
                if let Some(curve) = retired {
                    self.reclaimer.defer(Reclaim::AutomationCurve(curve));
                }
            }
            AudioCommand::SetBusSend {
                source,
                target,
                level,
                tap,
            } => {
                let previous = self.graph.layout.send_index(source, target, tap);
                if self.graph.layout.set_send(source, target, level, tap)
                    && level == 0.0
                    && let Some(slot) = previous
                {
                    let curve = std::mem::take(&mut self.graph.send_automation[slot]);
                    self.reclaimer.defer(Reclaim::AutomationCurve(curve));
                }
            }
            _ => unreachable!("routing command dispatch"),
        }
    }
}
