use super::*;
use crate::dsp::chain::EffectChain;
use acacia_audio_effects::MAX_EFFECTS;
test_access! {

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ChainTiming {
    pub padding: [usize; MAX_EFFECTS],
    pub keys: [Option<usize>; MAX_EFFECTS],
    pub offsets: [usize; MAX_EFFECTS],
    pub latency: usize,
}
}

fn processors(
    chain: &EffectChain,
) -> impl Iterator<Item = (usize, &dyn acacia_audio_effects::DspEffect)> {
    chain.order.slots().iter().filter_map(|&slot| {
        chain.slots[slot]
            .as_ref()
            .filter(|_| !chain.bypass[slot])
            .map(|effect| (slot, effect.processor.as_ref()))
    })
}

fn destinations(voice: &ActiveVoice, layout: &GraphLayout) -> u64 {
    std::iter::once(voice.bus)
        .chain(voice.all_sends().map(|send| send.bus))
        .filter_map(|bus| layout.index(bus))
        .fold(0, |mask, index| mask | (1 << index))
}

fn audible_voices(voices: &VoiceTable) -> impl Iterator<Item = &ActiveVoice> {
    voices
        .slots()
        .iter()
        .flatten()
        .filter(|voice| voice.physical_slot.is_some())
}

impl LatencyCompensation {
    pub(super) fn plan_detectors(&mut self, graph: &BusGraph, voices: &VoiceTable) {
        let mut reach = [0u64; MAX_BUSES];
        for (index, route) in graph.layout.routes.iter().enumerate() {
            if let Some(parent) = route.parent {
                reach[index] |= 1 << parent;
            }
            if let Some(key) = route
                .sidechain
                .and_then(|duck| graph.layout.index(duck.key_bus))
            {
                reach[key] |= 1 << index;
            }
            for (_, effect) in processors(&graph.buses[index].effects) {
                if let Some(key) = effect.sidechain().and_then(|key| graph.layout.index(key)) {
                    reach[key] |= 1 << index;
                }
            }
        }
        for send in graph
            .layout
            .sends
            .iter()
            .flatten()
            .filter(|send| send.level > 0.0)
        {
            reach[send.source as usize] |= 1 << send.target;
        }
        for voice in audible_voices(voices) {
            let targets = destinations(voice, &graph.layout);
            for (_, effect) in processors(&voice.effects) {
                if let Some(key) = effect.sidechain().and_then(|key| graph.layout.index(key)) {
                    reach[key] |= targets;
                }
            }
        }
        for via in 0..self.bus_count {
            for source in 0..self.bus_count {
                if reach[source] & (1 << via) != 0 {
                    reach[source] |= reach[via];
                }
            }
        }
        self.timings.fill(ChainTiming::default());
        for (index, bus) in graph.buses.iter().enumerate() {
            self.timings[self.voice_count + index].keys =
                aligned_keys(&bus.effects, 1 << index, &reach, &graph.layout);
        }
        for voice in audible_voices(voices) {
            let slot = voice.physical_slot.expect("physical voice");
            self.timings[slot].keys = aligned_keys(
                &voice.effects,
                destinations(voice, &graph.layout),
                &reach,
                &graph.layout,
            );
        }

        // Earliest causal arrival, including a delayed key's own processors.
        // Feedback keys retain the explicit fixed-block feedback delay; they
        // cannot be aligned to their own not-yet-produced source samples.
        let mut earliest = [0usize; MAX_BUSES];
        for _ in 0..=self.bus_count {
            let before = earliest;
            let mut inputs = [0usize; MAX_BUSES];
            for voice in audible_voices(voices) {
                let slot = voice.physical_slot.expect("physical voice");
                let spatial = self
                    .voice_latency(voice)
                    .saturating_sub(voice.effects.latency_frames());
                prepare_chain(&mut self.timings[slot], &voice.effects, 0, &earliest);
                let latency = self.timings[slot].latency.saturating_add(spatial);
                let targets = destinations(voice, &graph.layout);
                for (index, input) in inputs[..self.bus_count].iter_mut().enumerate() {
                    if targets & (1 << index) != 0 {
                        *input = (*input).max(latency);
                    }
                }
            }
            for &index in &graph.layout.order[..self.bus_count] {
                let index = index as usize;
                let timing = &mut self.timings[self.voice_count + index];
                prepare_chain(
                    timing,
                    &graph.buses[index].effects,
                    inputs[index],
                    &earliest,
                );
                earliest[index] = inputs[index].saturating_add(timing.latency);
                if let Some(parent) = graph.layout.routes[index].parent {
                    inputs[parent as usize] = inputs[parent as usize].max(earliest[index]);
                }
                for send in graph.layout.sends.iter().flatten() {
                    if send.source as usize == index && send.level > 0.0 {
                        inputs[send.target as usize] =
                            inputs[send.target as usize].max(earliest[index]);
                    }
                }
            }
            if earliest == before {
                break;
            }
        }
    }

    pub(super) fn plan_paths(&mut self, graph: &BusGraph, voices: &VoiceTable) {
        self.downstream.fill(0);
        self.path.fill(0);
        for _ in 0..=self.bus_count {
            let before = (self.path, self.downstream);
            for &index in graph.layout.order[..self.bus_count].iter().rev() {
                let index = index as usize;
                let route = graph.layout.routes[index];
                let mut downstream = route.parent.map_or(0, |parent| self.path[parent as usize]);
                for send in graph.layout.sends.iter().flatten() {
                    if send.source as usize == index && send.level > 0.0 {
                        downstream = downstream.max(self.path[send.target as usize]);
                    }
                }
                self.downstream[index] = self.downstream[index].max(downstream);
                self.path[index] = self.downstream[index]
                    .saturating_add(self.timings[self.voice_count + index].latency);
                let timing = &self.timings[self.voice_count + index];
                constrain_keys(
                    timing,
                    &graph.buses[index].effects,
                    self.path[index],
                    &mut self.downstream,
                );
            }
            for voice in audible_voices(voices) {
                let timing = &self.timings[voice.physical_slot.expect("physical voice")];
                constrain_keys(
                    timing,
                    &voice.effects,
                    self.meter.budget as usize,
                    &mut self.downstream,
                );
            }
            if (self.path, self.downstream) == before {
                break;
            }
        }
        for (index, bus) in graph.buses.iter().enumerate() {
            finish_offsets(
                &mut self.timings[self.voice_count + index],
                &bus.effects,
                self.path[index],
                &self.downstream,
            );
        }
        for voice in audible_voices(voices) {
            finish_offsets(
                &mut self.timings[voice.physical_slot.expect("physical voice")],
                &voice.effects,
                self.meter.budget as usize,
                &self.downstream,
            );
        }
    }

    pub(super) fn compensated_voice_latency(&self, voice: &ActiveVoice) -> usize {
        self.voice_latency(voice)
            .saturating_add(voice.physical_slot.map_or(0, |slot| {
                self.timings[slot]
                    .padding
                    .iter()
                    .copied()
                    .fold(0, usize::saturating_add)
            }))
    }
}

fn aligned_keys(
    chain: &EffectChain,
    targets: u64,
    reach: &[u64; MAX_BUSES],
    layout: &GraphLayout,
) -> [Option<usize>; MAX_EFFECTS] {
    let mut keys = [None; MAX_EFFECTS];
    for (slot, effect) in processors(chain) {
        if let Some(key) = effect.sidechain().and_then(|key| layout.index(key)) {
            let feedback = targets & (1 << key) != 0
                || reach.iter().enumerate().any(|(index, reachable)| {
                    targets & (1 << index) != 0 && reachable & (1 << key) != 0
                });
            if !feedback {
                keys[slot] = Some(key);
            }
        }
    }
    keys
}

fn prepare_chain(
    timing: &mut ChainTiming,
    chain: &EffectChain,
    input: usize,
    earliest: &[usize; MAX_BUSES],
) {
    let mut cursor = input;
    timing.padding.fill(0);
    for (slot, effect) in processors(chain) {
        let padding = timing.keys[slot].map_or(0, |key| earliest[key].saturating_sub(cursor));
        timing.padding[slot] = padding;
        cursor = cursor
            .saturating_add(padding)
            .saturating_add(effect.latency_frames());
    }
    timing.latency = cursor.saturating_sub(input);
}

fn constrain_keys(
    timing: &ChainTiming,
    chain: &EffectChain,
    path: usize,
    downstream: &mut [usize; MAX_BUSES],
) {
    let mut prefix = 0usize;
    for (slot, effect) in processors(chain) {
        prefix = prefix.saturating_add(timing.padding[slot]);
        if let Some(key) = timing.keys[slot] {
            downstream[key] = downstream[key].max(path.saturating_sub(prefix));
        }
        prefix = prefix.saturating_add(effect.latency_frames());
    }
}

fn finish_offsets(
    timing: &mut ChainTiming,
    chain: &EffectChain,
    path: usize,
    downstream: &[usize; MAX_BUSES],
) {
    let mut prefix = 0usize;
    for (slot, effect) in processors(chain) {
        prefix = prefix.saturating_add(timing.padding[slot]);
        if let Some(key) = timing.keys[slot] {
            timing.offsets[slot] = downstream[key].saturating_add(prefix).saturating_sub(path);
        }
        prefix = prefix.saturating_add(effect.latency_frames());
    }
}
