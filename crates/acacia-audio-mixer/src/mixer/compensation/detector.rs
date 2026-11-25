use super::*;
use acacia_audio_effects::DspSidechainInternal;
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_effects::dsp::DspSidechain;
test_access! {

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct KeyHistory {
    pub range: std::ops::Range<u64>,
    pub latency: usize,
}
}

test_access! {

pub(crate) struct ChainCompensation<'a> {
    compensation: &'a mut LatencyCompensation,
    chain: usize,
    owner: u32,
    epoch: u64,
    start: u64,
}
}

impl LatencyCompensation {
    pub(crate) fn chain(
        &mut self,
        chain: usize,
        owner: u32,
        epoch: u64,
        start: u64,
    ) -> Option<ChainCompensation<'_>> {
        self.active.then_some(ChainCompensation {
            compensation: self,
            chain,
            owner,
            epoch,
            start,
        })
    }

    pub(crate) fn bus_chain(&mut self, bus: usize, start: u64) -> Option<ChainCompensation<'_>> {
        self.chain(self.voice_count + bus, bus as u32, 0, start)
    }

    pub(super) fn route_count(&self) -> usize {
        self.voice_count * VOICE_ROUTES + self.bus_count + self.send_count
    }

    pub(super) fn history_stride(&self) -> usize {
        (self.meter.budget as usize + self.max_frames * 2) * self.channels
    }

    pub(crate) fn record_key(&mut self, bus: usize, samples: &[f32], start: u64) {
        if !self.active
            || !self
                .timings
                .iter()
                .any(|timing| timing.keys.contains(&Some(bus)))
        {
            self.key_history[bus].range = 0..0;
            return;
        }
        let stride = self.history_stride();
        let offset = self.lines.len() * self.stride + bus * stride;
        let latency = (self.meter.budget as usize).saturating_sub(self.downstream[bus]);
        let history = &mut self.key_history[bus];
        if history.latency != latency || start != history.range.end {
            history.range = start..start;
            history.latency = latency;
        }
        let capacity = stride / self.channels;
        for (index, frame) in samples.chunks_exact(self.channels).enumerate() {
            let sample = start.saturating_add(index as u64);
            let slot = (sample % capacity as u64) as usize * self.channels;
            self.memory[offset + slot..offset + slot + self.channels].copy_from_slice(frame);
            history.range.end = sample.saturating_add(1);
        }
        history.range.start = history
            .range
            .start
            .max(history.range.end.saturating_sub(capacity as u64));
    }
}

impl ChainCompensation<'_> {
    pub(crate) fn delay(&mut self, slot: usize, samples: &mut [f32]) {
        let compensation = &mut self.compensation;
        let index = compensation.route_count() + self.chain * MAX_EFFECTS + slot;
        let start = index * compensation.stride;
        let delay = compensation.timings[self.chain].padding[slot] * compensation.channels;
        let key = RouteKey {
            owner: self.owner,
            target: 0,
            tap: 0,
            epoch: self.epoch,
        };
        compensation.lines[index].process(
            &mut compensation.memory[start..start + compensation.stride],
            key,
            delay,
            samples,
        );
    }

    pub(crate) fn input(&self, slot: usize) -> Option<DspSidechain<'_>> {
        let compensation = &self.compensation;
        let timing = &compensation.timings[self.chain];
        let key = timing.keys[slot]?;
        let stride = compensation.history_stride();
        let offset = compensation.lines.len() * compensation.stride + key * stride;
        let history = &compensation.key_history[key];
        let latency =
            (compensation.meter.budget as usize).saturating_sub(compensation.downstream[key]);
        Some(
            DspSidechain::history(
                &compensation.memory[offset..offset + stride],
                compensation.channels,
                if history.latency == latency {
                    history.range.clone()
                } else {
                    0..0
                },
                self.start,
                compensation.max_frames,
            )
            .delayed_origin(timing.offsets[slot]),
        )
    }
}
