use crate::AudioMixer;
use crate::inspection::{AudioBusInspection, effect_snapshot};
use acacia_audio_clock::{EffectHandle, EffectTarget};
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use acacia_audio_mixer::voice::routing::VoiceSend;

impl AudioMixer {}

pub trait AudioMixerInternal: Sized {
    fn inspect_buses(&self) -> Vec<AudioBusInspection>;
}

impl AudioMixerInternal for AudioMixer {
    fn inspect_buses(&self) -> Vec<AudioBusInspection> {
        self.buses
            .iter()
            .enumerate()
            .map(|(index, bus)| {
                let effects = bus
                    .effect_order
                    .slots()
                    .iter()
                    .copied()
                    .filter_map(|slot| {
                        let effect = bus.effects[slot].as_ref()?;
                        let handle = EffectHandle {
                            target: EffectTarget::Bus(bus.id),
                            slot,
                            generation: effect.generation,
                        };
                        Some(effect_snapshot(
                            handle,
                            effect,
                            self.effect_latency_frames(handle)
                                .unwrap_or(effect.latency_frames),
                            self.effect_cost(handle).unwrap_or_default(),
                        ))
                    })
                    .collect();
                AudioBusInspection {
                    id: bus.id,
                    path: bus.path.clone(),
                    parent: bus.parent,
                    vca: bus.vca,
                    volume: bus.volume,
                    muted: bus.muted,
                    soloed: bus.soloed,
                    paused: bus.paused,
                    meter: bus.meter(),
                    cost: bus.cost(),
                    effects,
                    sends: self
                        .sends()
                        .filter(|send| usize::from(send.source) == index)
                        .map(|send| VoiceSend {
                            bus: self.layout.routes()[usize::from(send.target)].id,
                            level: send.level,
                            tap: send.tap,
                        })
                        .collect(),
                }
            })
            .collect()
    }
}
