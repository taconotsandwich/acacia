use super::analysis::{AudioAnalyzer, MAX_BUS_ANALYZERS};
use super::bus::Bus;
use super::compensation::{LatencyCompensation, MixBuffers};
use super::limits::RenderLimits;
use super::topology::GraphLayout;
use crate::config::{AudioConfig, SendTap, db_to_linear};
use crate::dsp::chain::EffectChain;
use crate::voice::fade::FadeState;
use crate::voice::modulation::block::ModulationBlock;
use crate::voice::sidechain::SidechainInputs;
use crate::{AudioError, BusId, ModulationTarget};

#[derive(Debug)]
pub struct Vca {
    pub name: String,
    pub volume: f32,
    pub(crate) fade: FadeState,
    gains: Box<[f32]>,
}

#[derive(Debug)]
pub struct BusGraph {
    preparation: AudioConfig,
    processed: bool,
    pub buses: Box<[Bus]>,
    pub vcas: Box<[Vca]>,
    pub(crate) layout: GraphLayout,
    pub(crate) send_automation: Box<[crate::AutomationCurve]>,
    send_buffer: Box<[f32]>,
    modulation: ModulationBlock,
    modulation_inputs: SidechainInputs,
    pub(crate) solo: super::solo::SoloRouting,
    pub(crate) profile: super::profile::RenderProfile,
    default_layout: GraphLayout,
    defaults: Box<[f32]>,
    vca_defaults: Box<[f32]>,
    effect_configs: Box<[Vec<crate::dsp::DspEffectConfig>]>,
    duck_gains: Box<[f32]>,
    pub(crate) limits: RenderLimits,
    pub(crate) sample_rate: u32,
}

impl BusGraph {
    pub fn from_config(config: &AudioConfig, limits: &RenderLimits) -> Result<Self, AudioError> {
        let limits = limits.normalized();
        let layout = GraphLayout::from_config(config)?;
        let mut buses = Vec::with_capacity(layout.routes.len());
        for (index, route) in layout.routes.iter().enumerate() {
            let (name, volume_db, effects) = if index == 0 {
                (
                    "Master",
                    config.master.volume_db,
                    config.master.effects.as_slice(),
                )
            } else {
                let bus = &config.buses[index - 1];
                (bus.name.as_str(), bus.volume_db, bus.effects.as_slice())
            };
            let mut bus = Bus::new(
                route.id,
                name.into(),
                route.parent.map(|p| layout.routes[p as usize].id),
                limits.sample_capacity(),
            );
            bus.volume = db_to_linear(volume_db);
            bus.sidechain_levels.prepare(limits.max_frames);
            bus.fade = FadeState::new_instant(bus.volume);
            bus.effects = EffectChain::from_config(effects, limits, config.sample_rate);
            bus.children = layout
                .routes
                .iter()
                .filter(|r| r.parent == Some(index as u16))
                .map(|r| r.id)
                .collect();
            buses.push(bus);
        }
        let vcas: Vec<Vca> = config
            .vcas
            .iter()
            .map(|vca| {
                let volume = db_to_linear(vca.volume_db);
                Vca {
                    name: vca.name.clone(),
                    volume,
                    fade: FadeState::new_instant(volume),
                    gains: vec![volume; limits.max_frames].into_boxed_slice(),
                }
            })
            .collect();
        let mut modulation = ModulationBlock::default();
        modulation.reserve(limits.max_frames);
        let mut modulation_inputs = SidechainInputs::default();
        modulation_inputs.reserve(limits.max_frames);
        Ok(Self {
            preparation: config.clone(),
            processed: false,
            modulation,
            modulation_inputs,
            duck_gains: vec![1.0; limits.max_frames].into_boxed_slice(),
            solo: Default::default(),
            profile: Default::default(),
            effect_configs: std::iter::once(config.master.effects.clone())
                .chain(config.buses.iter().map(|bus| bus.effects.clone()))
                .collect(),
            limits,
            sample_rate: config.sample_rate,
            defaults: buses.iter().map(|bus| bus.volume).collect(),
            vca_defaults: vcas.iter().map(|vca| vca.volume).collect(),
            send_automation: (0..layout.sends.len())
                .map(|_| Default::default())
                .collect(),
            send_buffer: vec![0.0; limits.sample_capacity()].into_boxed_slice(),
            default_layout: layout.clone(),
            layout,
            buses: buses.into_boxed_slice(),
            vcas: vcas.into_boxed_slice(),
        })
    }

    pub(crate) fn prepare(&mut self, limits: RenderLimits, sample_rate: u32) {
        self.modulation.reserve(limits.max_frames);
        self.modulation_inputs.reserve(limits.max_frames);
        if self.send_buffer.len() != limits.sample_capacity() {
            self.send_buffer = vec![0.0; limits.sample_capacity()].into_boxed_slice();
        }
        if self.duck_gains.len() != limits.max_frames {
            self.duck_gains = vec![1.0; limits.max_frames].into_boxed_slice();
        }
        if limits != self.limits || sample_rate != self.sample_rate {
            for (bus, config) in self.buses.iter_mut().zip(&self.effect_configs) {
                bus.sidechain_levels.reset();
                bus.effects = EffectChain::from_config(config, limits, sample_rate);
                bus.effects.sync_modulation(&bus.modulators);
                bus.meter.reset_effect_meters();
            }
            self.limits = limits;
            self.sample_rate = sample_rate;
            self.preparation.sample_rate = sample_rate;
        }
        for bus in &mut self.buses {
            bus.sidechain_levels.prepare(limits.max_frames);
            bus.mix_buffer.resize(limits.sample_capacity(), 0.0);
        }
        for vca in &mut self.vcas {
            vca.gains = vec![vca.volume; limits.max_frames].into_boxed_slice();
        }
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.layout.index(id).map(|index| &mut self.buses[index])
    }

    pub(crate) fn recording_config(&self) -> Option<&AudioConfig> {
        (!self.processed
            && self.layout == self.default_layout
            && self
                .send_automation
                .iter()
                .all(|curve| curve.bounds().is_none()))
        .then_some(&self.preparation)
    }

    /// Put `analyzer` in the bus's slot and return what was there. An
    /// unknown bus or slot returns `analyzer` itself, for the caller to
    /// reclaim.
    pub(crate) fn set_analyzer(
        &mut self,
        bus: BusId,
        slot: usize,
        analyzer: Option<Box<dyn AudioAnalyzer>>,
    ) -> Option<Box<dyn AudioAnalyzer>> {
        match self.find_bus_mut(bus) {
            Some(bus) if slot < MAX_BUS_ANALYZERS => {
                std::mem::replace(&mut bus.analyzers[slot], analyzer)
            }
            _ => analyzer,
        }
    }

    pub(crate) fn paused(&self, id: BusId) -> bool {
        let mut index = self.layout.index(id).unwrap_or(0);
        loop {
            if self.buses[index].paused {
                return true;
            }
            let Some(parent) = self.layout.routes[index].parent else {
                return false;
            };
            index = parent as usize;
        }
    }

    pub(crate) fn process(
        &mut self,
        frames: usize,
        channels: usize,
        rate: u32,
        start_sample: u64,
        mut compensation: Option<&mut LatencyCompensation>,
    ) {
        self.processed = true;
        self.profile.begin_if_needed(&self.layout);
        let samples = frames * channels;
        for vca in &mut self.vcas {
            for gain in &mut vca.gains[..frames] {
                *gain = vca.fade.advance();
            }
        }
        for position in 0..self.buses.len() {
            let stopwatch = super::cost::Stopwatch::start();
            let index = self.layout.order[position] as usize;
            let route = self.layout.routes[index];
            let paused = self.paused(route.id);
            if paused {
                self.buses[index].mix_buffer[..samples].fill(0.0);
                self.buses[index].observe(samples, channels, rate, start_sample);
                self.profile.bus(index, stopwatch.elapsed());
                continue;
            }
            self.modulation_inputs.prepare(
                &self.buses[index].modulators,
                &self.buses,
                start_sample,
                frames,
            );
            self.modulation.prepare(
                &mut self.buses[index].modulators,
                frames,
                rate,
                &self.modulation_inputs,
            );
            let modulates_gain = self.modulation.has(ModulationTarget::Volume);
            if let Some(duck) = route.sidechain {
                let key = self
                    .layout
                    .index(duck.key_bus)
                    .expect("validated sidechain key");
                let mut previous = self.buses[index].duck_gain;
                super::ducking::gains(
                    &self.buses[key].mix_buffer[..samples],
                    channels,
                    rate,
                    duck,
                    &mut previous,
                    &mut self.duck_gains[..frames],
                );
                self.buses[index].duck_gain = previous;
            } else {
                self.buses[index].duck_gain = 1.0;
                self.duck_gains[..frames].fill(1.0);
            }
            {
                let bus = &mut self.buses[index];
                bus.effects.process(
                    &mut bus.mix_buffer[..samples],
                    crate::dsp::chain::ProcessBlock {
                        frames,
                        channels,
                        sample_rate: rate,
                        dsp_sample: start_sample,
                    },
                    Some(&bus.meter.effects),
                    Some(&self.modulation),
                );
            }
            self.route_sends(
                index,
                samples,
                channels,
                start_sample,
                SendTap::PreFader,
                compensation.as_deref_mut(),
            );
            {
                let bus = &mut self.buses[index];
                for (frame_index, frame) in bus.mix_buffer[..samples]
                    .chunks_exact_mut(channels)
                    .enumerate()
                {
                    let vca_gain = route
                        .vca
                        .map_or(1.0, |vca| self.vcas[vca as usize].gains[frame_index]);
                    let gain = bus.fade.advance()
                        * bus
                            .gain_automation
                            .value_at(start_sample.saturating_add(frame_index as u64))
                            .unwrap_or(1.0);
                    let gain = if modulates_gain {
                        self.modulation
                            .apply(ModulationTarget::Volume, frame_index, gain)
                            .max(0.0) as f32
                    } else {
                        gain
                    };
                    let gain = gain
                        * bus
                            .snapshot
                            .gain_at(start_sample.saturating_add(frame_index as u64))
                        * vca_gain
                        * self.duck_gains[frame_index]
                        * if bus.muted { 0.0 } else { 1.0 };
                    for sample in frame {
                        *sample *= gain;
                        if !sample.is_finite() {
                            *sample = 0.0;
                        }
                    }
                }
                bus.observe(samples, channels, rate, start_sample);
            }
            self.route_sends(
                index,
                samples,
                channels,
                start_sample,
                SendTap::PostFader,
                compensation.as_deref_mut(),
            );
            if let Some(parent) = route.parent {
                if !self.solo.bus_route(index, parent as usize) {
                    if let Some(compensation) = compensation.as_deref_mut() {
                        compensation.skip_bus(index);
                    }
                    self.profile.bus(index, stopwatch.elapsed());
                    continue;
                }
                add_bus(
                    &mut self.buses,
                    BusMix {
                        source: index,
                        target: parent as usize,
                        samples,
                        channels,
                        start_sample,
                        gain: 1.0,
                        route: index,
                        tap: 0,
                    },
                    None,
                    compensation.as_deref_mut(),
                );
            }
            self.profile.bus(index, stopwatch.elapsed());
        }
        self.profile.publish(&self.buses);
    }

    fn route_sends(
        &mut self,
        source: usize,
        samples: usize,
        channels: usize,
        start_sample: u64,
        tap: SendTap,
        mut compensation: Option<&mut LatencyCompensation>,
    ) {
        for (slot, send) in self.layout.sends.iter().enumerate() {
            let Some(send) = send else {
                continue;
            };
            let target = ModulationTarget::SendLevel {
                bus: self.layout.routes[send.target as usize].id,
                tap,
            };
            let modulated = self.modulation.has(target);
            if send.source as usize == source && send.tap == tap && (send.level > 0.0 || modulated)
            {
                if !self.solo.bus_route(source, send.target as usize) {
                    if let Some(compensation) = compensation.as_deref_mut() {
                        compensation.skip_bus(self.layout.routes.len() + slot);
                    }
                    continue;
                }
                add_bus(
                    &mut self.buses,
                    BusMix {
                        source,
                        target: send.target as usize,
                        samples,
                        channels,
                        start_sample,
                        gain: send.level,
                        route: self.layout.routes.len() + slot,
                        tap: if tap == SendTap::PreFader { 1 } else { 2 },
                    },
                    (self.send_automation[slot].bounds().is_some() || modulated).then_some(
                        SendControl {
                            curve: &self.send_automation[slot],
                            modulation: modulated.then_some((&self.modulation, target)),
                            buffer: &mut self.send_buffer,
                        },
                    ),
                    compensation.as_deref_mut(),
                );
            }
        }
    }

    pub(crate) fn reset(&mut self) {
        for curve in &mut self.send_automation {
            curve.disable();
        }
        self.solo = Default::default();
        self.layout
            .routes
            .copy_from_slice(&self.default_layout.routes);
        self.layout
            .sends
            .copy_from_slice(&self.default_layout.sends);
        self.layout.order = self.default_layout.order;
        for (bus, volume) in self.buses.iter_mut().zip(&self.defaults) {
            bus.volume = *volume;
            bus.fade = FadeState::new_instant(*volume);
            bus.snapshot.disable();
            bus.gain_automation.disable();
            bus.muted = false;
            bus.soloed = false;
            bus.paused = false;
            bus.duck_gain = 1.0;
            bus.sidechain_levels.reset();
            for modulator in bus.modulators.iter_mut().flatten() {
                modulator.control(crate::ModulatorAction::Restart { release: false });
            }
            bus.effects.reset();
            bus.effects.disable_automation();
            bus.effects.bypass.fill(false);
            bus.meter.reset();
            for analyzer in bus.analyzers.iter_mut().flatten() {
                analyzer.reset();
            }
            bus.clear_buffer();
        }
        for (vca, volume) in self.vcas.iter_mut().zip(&self.vca_defaults) {
            vca.volume = *volume;
            vca.fade = FadeState::new_instant(*volume);
        }
    }
}

struct BusMix {
    source: usize,
    target: usize,
    samples: usize,
    channels: usize,
    start_sample: u64,
    gain: f32,
    route: usize,
    tap: u8,
}

struct SendControl<'a> {
    curve: &'a crate::AutomationCurve,
    modulation: Option<(&'a ModulationBlock, ModulationTarget)>,
    buffer: &'a mut [f32],
}

fn add_bus(
    buses: &mut [Bus],
    mix: BusMix,
    automation: Option<SendControl<'_>>,
    compensation: Option<&mut LatencyCompensation>,
) {
    let BusMix {
        source,
        target,
        samples,
        gain,
        ..
    } = mix;
    let (source, target) = if source < target {
        let (left, right) = buses.split_at_mut(target);
        (&left[source].mix_buffer, &mut right[0].mix_buffer)
    } else if source > target {
        let (left, right) = buses.split_at_mut(source);
        (&right[0].mix_buffer, &mut left[target].mix_buffer)
    } else {
        return;
    };
    let (input, gain) = if let Some(SendControl {
        curve,
        modulation,
        buffer,
    }) = automation
    {
        for (frame, (input, output)) in source[..samples]
            .chunks_exact(mix.channels)
            .zip(buffer[..samples].chunks_exact_mut(mix.channels))
            .enumerate()
        {
            let gain = gain
                * curve
                    .value_at(mix.start_sample.saturating_add(frame as u64))
                    .unwrap_or(1.0);
            let gain = modulation.map_or(gain, |(block, target)| {
                block.apply(target, frame, gain).max(0.0) as f32
            });
            for (output, input) in output.iter_mut().zip(input) {
                *output = input * gain;
            }
        }
        (&buffer[..samples], 1.0)
    } else {
        (&source[..samples], gain)
    };
    if let Some(compensation) = compensation {
        compensation.mix_bus(
            mix.route,
            mix.source,
            mix.target,
            mix.tap,
            MixBuffers {
                input,
                output: &mut target[..samples],
                gain,
            },
        );
    } else {
        for (target, source) in target[..samples].iter_mut().zip(input) {
            *target += source * gain;
        }
    }
}

#[cfg(test)]
#[path = "../tests/mixer/graph.rs"]
mod tests;
