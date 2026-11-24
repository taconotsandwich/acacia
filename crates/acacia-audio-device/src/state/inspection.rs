use crate::AudioState;
use crate::inspection::{AudioVoiceInspection, effect_snapshot};
use acacia_audio_clock::{EffectHandle, EffectTarget};

use acacia_audio_spatial::ListenerSelectionInternal;

impl AudioState {}

pub trait AudioStateInternal: Sized {
    fn inspect_voices(&self) -> Vec<AudioVoiceInspection>;
}

impl AudioStateInternal for AudioState {
    fn inspect_voices(&self) -> Vec<AudioVoiceInspection> {
        let mut voices: Vec<_> = self
            .voice_pool
            .virtual_voices
            .iter()
            .filter_map(|voice| {
                let tracked = self.tracked_voices.get(&voice.id)?;
                let graph = tracked.graph.as_ref().map(|graph| graph.inspection());
                let effects = tracked
                    .effect_order
                    .slots()
                    .iter()
                    .copied()
                    .filter_map(|slot| {
                        let effect = tracked.effects[slot].as_ref()?;
                        let handle = EffectHandle {
                            target: EffectTarget::Voice(voice.id),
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
                Some(AudioVoiceInspection {
                    id: voice.id,
                    bus: voice.bus,
                    volume: voice.volume,
                    playback_rate: voice.playback_rate,
                    pan: voice.pan,
                    priority: voice.priority,
                    status: tracked.monitor.read(),
                    position_seconds: tracked.monitor.position_seconds(),
                    played_seconds: tracked.monitor.played_seconds(),
                    sustaining: tracked.monitor.sustaining(),
                    dropped_markers: tracked.monitor.dropped_markers(),
                    looping: tracked.looping,
                    loop_region: tracked.loop_region.clone(),
                    listeners:
                        acacia_audio_spatial::spatial::listeners::ListenerSelection::from_bits(
                            tracked.listeners.load(std::sync::atomic::Ordering::Relaxed),
                        ),
                    sends: tracked.sends.iter().flatten().copied().collect(),
                    effects,
                    graph_inputs: graph.map(|(_, inputs)| inputs.to_vec()),
                    graph_id: graph.map(|(id, _)| id),
                })
            })
            .collect();
        voices.sort_by_key(|voice| voice.id);
        voices
    }
}
