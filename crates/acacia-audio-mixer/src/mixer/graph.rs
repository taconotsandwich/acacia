use crate::mixer::topology::GraphRoutingInternal;
use crate::mixer::topology::config::GraphLayoutInternal;

use super::bus::Bus;
use acacia_audio_analysis::{AudioAnalyzer, MAX_BUS_ANALYZERS};

use super::compensation::{LatencyCompensation, MixBuffers};

use acacia_audio_core::RenderLimits;

use super::topology::GraphLayout;

use acacia_audio_voice::voice::modulation::ModulationTarget;

use crate::config::{AudioConfig, db_to_linear};
use acacia_audio_clock::SendTap;

use crate::dsp::chain::EffectChain;

use acacia_audio_capture_api::FadeState;

use acacia_audio_voice::voice::modulation::block::ModulationBlock;

use acacia_audio_voice::voice::sidechain::SidechainInputs;

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory, BusId};

#[cfg(feature = "test-support")]
pub mod buffers;
#[cfg(not(feature = "test-support"))]
mod buffers;

use buffers::GraphScratch;

pub mod config;
pub mod meter;
pub mod prepared_meters;
#[cfg(feature = "test-support")]
pub mod recorded;
#[cfg(not(feature = "test-support"))]
pub(crate) mod recorded;

use config::PreparedConfig;

#[cfg(feature = "test-support")]
pub mod hdr;
#[cfg(not(feature = "test-support"))]
pub(crate) mod hdr;

use hdr::HdrWindows;

#[derive(Debug)]
pub struct Vca {
    pub name: String,
    pub volume: f32,
    #[cfg(feature = "test-support")]
    pub fade: FadeState,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade: FadeState,
    gains: DspBuffer<f32>,
    _name_storage: acacia_audio_core::memory::MemoryReservation,
}

#[derive(Debug)]
pub struct BusGraph {
    preparation: PreparedConfig,
    pub buses: DspBuffer<Bus>,
    pub vcas: DspBuffer<Vca>,
    #[cfg(feature = "test-support")]
    pub layout: GraphLayout,
    #[cfg(not(feature = "test-support"))]
    pub(crate) layout: GraphLayout,
    #[cfg(feature = "test-support")]
    pub send_automation: DspBuffer<acacia_audio_clock::AutomationCurve>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) send_automation: DspBuffer<acacia_audio_clock::AutomationCurve>,
    #[cfg(feature = "test-support")]
    pub hdr: HdrWindows,
    #[cfg(not(feature = "test-support"))]
    pub(crate) hdr: HdrWindows,
    scratch: GraphScratch,
    pub(crate) solo: super::solo::SoloRouting,
    #[cfg(feature = "test-support")]
    pub profile: super::profile::RenderProfile,
    #[cfg(not(feature = "test-support"))]
    pub(crate) profile: super::profile::RenderProfile,
    default_layout: GraphLayout,
    defaults: DspBuffer<f32>,
    vca_defaults: DspBuffer<f32>,
    #[cfg(feature = "test-support")]
    pub limits: RenderLimits,
    #[cfg(not(feature = "test-support"))]
    pub(crate) limits: RenderLimits,
    pub(crate) sample_rate: u32,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl BusGraph {
    pub fn from_config(
        config: &AudioConfig,
        limits: &RenderLimits,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        let limits = limits.normalized();
        let layout = GraphLayout::from_config(config, memory)?;
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            size_of::<Self>() as u64,
        )?;
        let preparation = PreparedConfig::new(config, memory)?;
        let scratch = GraphScratch::new(limits, memory)?;
        let buses = DspBuffer::try_from_fn(layout.routes.len(), memory, |index| {
            let route = &layout.routes[index];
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
                name,
                route.parent.map(|p| layout.routes[p as usize].id),
                limits.sample_capacity(),
                memory,
            )?;
            bus.volume = db_to_linear(volume_db);
            bus.sidechain_levels
                .prepare(limits.max_frames, limits.out_channels, memory)?;
            bus.fade = FadeState::new_instant(bus.volume);
            bus.effects = EffectChain::from_config(effects, limits, config.sample_rate, memory)?;
            let mut children = layout
                .routes
                .iter()
                .filter(|r| r.parent == Some(index as u16))
                .map(|r| r.id);
            bus.children = DspBuffer::try_from_fn(children.clone().count(), memory, |_| {
                Ok(children.next().expect("counted bus children"))
            })?;
            Ok(bus)
        })?;
        let vcas = DspBuffer::try_from_fn(config.vcas.len(), memory, |index| {
            let vca = &config.vcas[index];
            let volume = db_to_linear(vca.volume_db);
            let name_storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                vca.name.len() as u64,
            )?;
            Ok(Vca {
                name: vca.name.clone(),
                volume,
                fade: FadeState::new_instant(volume),
                gains: DspBuffer::filled(limits.max_frames, volume, memory)?,
                _name_storage: name_storage,
            })
        })?;
        let mut graph = Box::new(Self {
            preparation,
            scratch,
            solo: Default::default(),
            profile: Default::default(),
            limits,
            sample_rate: config.sample_rate,
            defaults: DspBuffer::try_from_fn(buses.len(), memory, |index| Ok(buses[index].volume))?,
            vca_defaults: DspBuffer::try_from_fn(vcas.len(), memory, |index| {
                Ok(vcas[index].volume)
            })?,
            send_automation: DspBuffer::try_from_fn(layout.sends.len(), memory, |_| {
                Ok(Default::default())
            })?,
            hdr: HdrWindows::new(buses.len(), limits, memory)?,
            default_layout: layout.copy(memory)?,
            layout,
            buses,
            vcas,
            _storage: storage,
        });
        graph.restore_authored_hdr();
        Ok(graph)
    }

    /// Open the windows the mixer declares, on a graph that holds none. A graph
    /// built from its config has them, so nothing has to send them again.
    fn restore_authored_hdr(&mut self) {
        let config = &*self.preparation;
        for index in 0..self.buses.len() {
            let window = match index {
                0 => config.master.hdr,
                _ => config.buses[index - 1].hdr,
            };
            if window.is_some() {
                self.hdr.restore(index, window, 0.0);
            }
        }
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.layout.index(id).map(|index| &mut self.buses[index])
    }
    test_access! {

        pub(crate) fn recording_config(&self) -> &AudioConfig {
            &self.preparation
        }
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
    test_access! {

        pub(crate) fn process(
            &mut self,
            frames: usize,
            channels: usize,
            rate: u32,
            start_sample: u64,
            mut compensation: Option<&mut LatencyCompensation>,
        ) {
            self.profile.begin_if_needed(&self.layout, &self.buses);
            let samples = frames * channels;
            for vca in &mut self.vcas {
                for gain in &mut vca.gains[..frames] {
                    *gain = vca.fade.advance();
                }
            }
            for position in 0..self.buses.len() {
                let stopwatch = acacia_audio_effects::cost::Stopwatch::start();
                let index = self.layout.order[position] as usize;
                let route = self.layout.routes[index];
                let paused = self.paused(route.id);
                if paused {
                    self.buses[index].mix_buffer[..samples].fill(0.0);
                    self.buses[index].observe(samples, channels, rate, start_sample);
                    if let Some(compensation) = compensation.as_deref_mut() {
                        compensation.record_key(
                            index,
                            &self.buses[index].mix_buffer[..samples],
                            start_sample,
                        );
                    }
                    self.profile.bus(index, stopwatch.elapsed());
                    continue;
                }
                self.scratch.modulation_inputs.prepare(
                    &self.buses[index].modulators,
                    &self.buses,
                    start_sample,
                    frames,
                );
                self.scratch.modulation.prepare(
                    &mut self.buses[index].modulators,
                    frames,
                    rate,
                    &self.scratch.modulation_inputs,
                );
                let modulates_gain = self.scratch.modulation.has(ModulationTarget::Volume);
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
                        &mut self.scratch.duck_gains[..frames],
                    );
                    self.buses[index].duck_gain = previous;
                } else {
                    self.buses[index].duck_gain = 1.0;
                    self.scratch.duck_gains[..frames].fill(1.0);
                }
                {
                    let (before, rest) = self.buses.split_at_mut(index);
                    let (bus, after) = rest.split_first_mut().expect("validated bus index");
                    let current_id = bus.id;
                    let current_history = &bus.sidechain_levels;
                    bus.effects.process(
                        &mut bus.mix_buffer[..samples],
                        crate::dsp::chain::ProcessBlock {
                            frames,
                            channels,
                            sample_rate: rate,
                            dsp_sample: start_sample,
                        },
                        Some(&bus.meter.effects),
                        Some(&self.scratch.modulation),
                        |key| {
                            if key == current_id {
                                Some(current_history.input(start_sample))
                            } else {
                                before
                                    .iter()
                                    .chain(after.iter())
                                    .find(|bus| bus.id == key)
                                    .map(|bus| bus.sidechain_levels.input(start_sample))
                            }
                        },
                        compensation
                            .as_deref_mut()
                            .and_then(|value| value.bus_chain(index, start_sample)),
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
                            self.scratch
                                .modulation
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
                            * self.scratch.duck_gains[frame_index]
                            * if bus.muted { 0.0 } else { 1.0 };
                        for sample in frame {
                            *sample *= gain;
                            if !sample.is_finite() {
                                *sample = 0.0;
                            }
                        }
                    }
                    bus.observe(samples, channels, rate, start_sample);
                    if let Some(compensation) = compensation.as_deref_mut() {
                        compensation.record_key(index, &bus.mix_buffer[..samples], start_sample);
                    }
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
            let modulated = self.scratch.modulation.has(target);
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
                            modulation: modulated.then_some((&self.scratch.modulation, target)),
                            buffer: &mut self.scratch.send_buffer,
                        },
                    ),
                    compensation.as_deref_mut(),
                );
            }
        }
    }
    test_access! {

        pub(crate) fn reset(&mut self) {
            self.hdr.reset();
            self.restore_authored_hdr();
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
                    modulator.control(acacia_audio_voice::voice::modulation::ModulatorAction::Restart { release: false });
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
    curve: &'a acacia_audio_clock::AutomationCurve,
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
