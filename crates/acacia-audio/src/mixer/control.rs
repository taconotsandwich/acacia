use super::RenderLimits;
use super::cost::CpuCost;
use super::meter::{BusMeter, BusMeterSnapshot};
use super::topology::GraphLayout;
use crate::config::db_to_linear;
use crate::dsp::chain::MAX_EFFECTS;
use crate::dsp::{DspEffect, DspEffectKind};
use crate::memory::{MemoryReservation, buffer::DspBuffer};
use crate::state::command_sink::CommandSink;
use crate::{AudioCommand, AudioConfig, AudioError, AudioState, BusId, Fade, VcaId};
use acacia_ecs::Resource;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct RenderResources {
    pub meters: Arc<super::prepared_meters::PreparedMeters>,
    pub physical_voices: usize,
    pub limits: RenderLimits,
    pub sample_rate: u32,
    pub mix_layout: Arc<crate::mixer::prepared_layout::PreparedLayout>,
}

mod effect_control;
pub use effect_control::{EffectControl, EffectLoadState, EffectParameters};

#[derive(Debug)]
pub struct BusInfo {
    automation: crate::clock::automation::AutomationTrack,
    pub id: BusId,
    pub path: String,
    pub parent: Option<BusId>,
    pub vca: Option<VcaId>,
    pub volume: f32,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    snapshot_mix: super::snapshot_ramp::SnapshotMix,
    modulators: [Option<crate::voice::modulation::control::ModulatorSlot>; crate::MAX_MODULATORS],
    effect_order: crate::dsp::chain::EffectOrder,
    pub effects: [Option<EffectControl>; MAX_EFFECTS],
    #[cfg(feature = "convolution")]
    preset_load: preset::loading::PresetLoad,
    meter: Arc<BusMeter>,
    pcm: [Option<Arc<crate::pcm::Shared>>; crate::pcm::MAX_SUBSCRIPTIONS],
    #[cfg(feature = "analysis")]
    spectrum: Option<Arc<crate::analysis::SpectrumShared>>,
    #[cfg(feature = "analysis")]
    constant_q: Option<Arc<crate::analysis::ConstantQShared>>,
    loudness: Option<Arc<crate::analysis::LoudnessShared>>,
    envelope: Option<Arc<crate::analysis::EnvelopeShared>>,
    #[cfg(feature = "analysis")]
    onset: Option<Arc<crate::analysis::OnsetShared>>,
    #[cfg(feature = "wav")]
    capture: Option<super::capture::CaptureHandle>,
    _path_storage: MemoryReservation,
}

impl BusInfo {
    pub fn cost(&self) -> super::BusCpuCost {
        super::BusCpuCost {
            exclusive: self.meter.exclusive_cost.read(),
            inclusive: self.meter.inclusive_cost.read(),
        }
    }

    /// Start new exclusive and inclusive cost windows without changing levels or DSP.
    pub fn reset_cost(&self) {
        self.meter.exclusive_cost.reset();
        self.meter.inclusive_cost.reset();
    }

    pub fn meter(&self) -> BusMeterSnapshot {
        self.meter.read()
    }

    /// What the effect in `slot` costs the render thread; None for an
    /// empty slot.
    pub fn effect_cost(&self, slot: usize) -> Option<CpuCost> {
        self.effects.get(slot)?.as_ref()?;
        Some(self.meter.effects[slot].cost.read())
    }
}

#[derive(Debug)]
pub struct VcaInfo {
    pub id: VcaId,
    pub name: String,
    pub volume: f32,
    _name_storage: MemoryReservation,
}

pub struct AudioMixer {
    processors: crate::processor::AudioProcessors,
    memory: crate::AudioMemory,
    #[cfg(feature = "convolution")]
    banks: crate::AudioBanks,
    #[cfg(feature = "convolution")]
    pending_impulses: std::collections::BTreeMap<(u32, usize), impulse_response::PendingImpulse>,
    snapshots: super::snapshots::Snapshots,
    compensation: Option<Arc<super::compensation::CompensationMeter>>,
    clock: Arc<crate::DspClock>,
    buses: DspBuffer<BusInfo>,
    vcas: DspBuffer<VcaInfo>,
    layout: GraphLayout,
    send_automation: DspBuffer<crate::clock::automation::AutomationTrack>,
    sender: CommandSink,
    resources: RenderResources,
}

impl Resource for AudioMixer {}

impl AudioMixer {
    pub(crate) fn reset_graph(
        config: &AudioConfig,
        resources: &RenderResources,
        memory: &crate::AudioMemory,
    ) -> Result<Box<super::graph::BusGraph>, AudioError> {
        let mut config = super::graph::config::PreparedConfig::new(config, memory)?;
        config.set_sample_rate(resources.sample_rate);
        let mut graph = super::graph::BusGraph::from_config(&config, &resources.limits, memory)?;
        if graph.buses.len() != resources.meters.len() {
            return Err(invalid(
                "buses",
                "live topology must match the installed output",
            ));
        }
        for (bus, meter) in graph.buses.iter_mut().zip(resources.meters.iter()) {
            bus.meter = Arc::clone(meter);
        }
        Ok(graph)
    }

    pub fn new(state: &AudioState, config: &AudioConfig) -> Result<Self, AudioError> {
        let layout = GraphLayout::from_config(config, &state.memory())?;
        let resources = match state.render_resources() {
            Some(resources) => resources,
            None => {
                let mix_layout =
                    super::prepared_layout::PreparedLayout::from_config(config, &state.memory())?;
                RenderResources {
                    physical_voices: config.physical_voices.clamp(1, 256) as usize,
                    meters: super::prepared_meters::PreparedMeters::new(
                        (0..layout.routes.len()).map(|_| BusMeter::new(&state.memory())),
                        &state.memory(),
                    )?,
                    limits: RenderLimits::new(config.buffer_size as usize, mix_layout.channels()),
                    mix_layout,
                    sample_rate: config.sample_rate,
                }
            }
        };
        let memory = state.memory();
        let buses = DspBuffer::try_from_fn(layout.routes.len(), &memory, |index| {
            let route = &layout.routes[index];
            let (path, volume, effects) = if index == 0 {
                ("Master", config.master.volume_db, &config.master.effects)
            } else {
                let bus = &config.buses[index - 1];
                (bus.name.as_str(), bus.volume_db, &bus.effects)
            };
            let path_storage =
                memory.reserve(crate::AudioMemoryCategory::Dsp, path.len() as u64)?;
            let mut controls = std::array::from_fn(|_| None);
            for (control, config) in controls.iter_mut().zip(effects) {
                let processor = config.build(
                    resources.limits.max_frames,
                    resources.limits.out_channels,
                    resources.sample_rate,
                    &state.memory(),
                )?;
                *control = Some(EffectControl::from_effect(
                    processor.as_ref(),
                    &state.memory(),
                )?);
            }
            Ok(BusInfo {
                automation: Default::default(),
                id: route.id,
                path: path.into(),
                parent: route.parent.map(|p| layout.routes[p as usize].id),
                vca: route.vca.map(|vca| VcaId(u32::from(vca))),
                volume: db_to_linear(volume),
                muted: false,
                soloed: false,
                paused: false,
                snapshot_mix: Default::default(),
                modulators: [None; crate::MAX_MODULATORS],
                effect_order: crate::dsp::chain::EffectOrder::from_count(effects.len()),
                effects: controls,
                #[cfg(feature = "convolution")]
                preset_load: Default::default(),
                meter: Arc::clone(&resources.meters[index]),
                pcm: std::array::from_fn(|_| None),
                #[cfg(feature = "analysis")]
                spectrum: None,
                #[cfg(feature = "analysis")]
                constant_q: None,
                loudness: None,
                envelope: None,
                #[cfg(feature = "analysis")]
                onset: None,
                #[cfg(feature = "wav")]
                capture: None,
                _path_storage: path_storage,
            })
        })?;
        let vcas = DspBuffer::try_from_fn(config.vcas.len(), &memory, |index| {
            let vca = &config.vcas[index];
            let storage = memory.reserve(crate::AudioMemoryCategory::Dsp, vca.name.len() as u64)?;
            Ok(VcaInfo {
                id: VcaId(index as u32),
                name: vca.name.clone(),
                volume: db_to_linear(vca.volume_db),
                _name_storage: storage,
            })
        })?;
        let send_automation =
            DspBuffer::try_from_fn(layout.sends.len(), &memory, |_| Ok(Default::default()))?;
        #[allow(unused_mut)]
        let mut mixer = Self {
            processors: state.processors()?.clone(),
            memory: state.memory(),
            #[cfg(feature = "convolution")]
            banks: state.banks().clone(),
            #[cfg(feature = "convolution")]
            pending_impulses: Default::default(),
            snapshots: super::snapshots::Snapshots::new(state.memory()),
            compensation: None,
            clock: state.clock_handle(),
            buses,
            vcas,
            send_automation,
            layout,
            sender: state.command_sink(),
            resources,
        };
        #[cfg(feature = "convolution")]
        mixer.queue_config_impulses(config);
        Ok(mixer)
    }

    pub fn processors(&self) -> &crate::processor::AudioProcessors {
        &self.processors
    }

    pub fn buses(&self) -> &[BusInfo] {
        &self.buses
    }
    pub fn sample_rate(&self) -> u32 {
        self.resources.sample_rate
    }
    pub fn vcas(&self) -> &[VcaInfo] {
        &self.vcas
    }
    pub fn bus(&self, id: BusId) -> Option<&BusInfo> {
        self.layout.index(id).map(|i| &self.buses[i])
    }
    pub fn bus_volume(&self, id: BusId) -> Option<f32> {
        self.bus(id).map(|bus| bus.volume)
    }
    pub fn find_bus(&self, path: &str) -> Option<BusId> {
        self.buses.iter().find(|b| b.path == path).map(|b| b.id)
    }
    pub fn find_vca(&self, name: &str) -> Option<VcaId> {
        self.vcas.iter().find(|v| v.name == name).map(|v| v.id)
    }

    pub fn vca(&self, id: VcaId) -> Option<&VcaInfo> {
        self.vcas.get(id.0 as usize)
    }
    pub fn vca_volume(&self, id: VcaId) -> Option<f32> {
        self.vca(id).map(|vca| vca.volume)
    }

    pub fn bus_meter(&self, id: BusId) -> Option<BusMeterSnapshot> {
        self.bus(id).map(BusInfo::meter)
    }

    /// The bus's HDR window as the render last ran it, if it has one.
    pub fn bus_hdr(&self, id: BusId) -> Option<crate::BusHdrInspection> {
        self.bus(id)?.meter.hdr.read(id)
    }

    fn bus_index(&self, bus: BusId) -> Result<usize, AudioError> {
        self.layout
            .index(bus)
            .ok_or_else(|| AudioError::InvalidBus(bus.0.to_string()))
    }

    pub fn set_bus_volume(
        &mut self,
        bus: BusId,
        volume: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        validate_gain(volume)?;
        validate_fade(fade)?;
        let index = self.bus_index(bus)?;
        self.sender
            .send(AudioCommand::SetBusVolume { bus, volume, fade })?;
        self.buses[index].volume = volume;
        Ok(())
    }

    pub fn set_bus_muted(&mut self, bus: BusId, muted: bool) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        self.sender
            .send(AudioCommand::SetBusMute { bus_id: bus, muted })?;
        self.buses[index].muted = muted;
        Ok(())
    }

    /// Add or remove a bus from the solo set. Solo includes its descendants,
    /// incoming audio paths, and effect returns. Other paths keep advancing;
    /// their output cannot enter the selected mix. Mute and pause still apply.
    pub fn set_bus_soloed(&mut self, bus: BusId, soloed: bool) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        self.sender.send(AudioCommand::SetBusSolo {
            bus_id: bus,
            soloed,
        })?;
        self.buses[index].soloed = soloed;
        Ok(())
    }

    pub fn set_bus_paused(&mut self, bus: BusId, paused: bool) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        self.sender.send(AudioCommand::SetBusPause {
            bus_id: bus,
            paused,
        })?;
        self.buses[index].paused = paused;
        Ok(())
    }

    pub fn set_vca_volume(
        &mut self,
        vca: VcaId,
        volume: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        validate_gain(volume)?;
        validate_fade(fade)?;
        let target = self
            .vcas
            .get_mut(vca.0 as usize)
            .ok_or_else(|| invalid("vca", "unknown VCA"))?;
        self.sender.send(AudioCommand::SetVcaVolume {
            vca: vca.0,
            volume,
            fade,
        })?;
        target.volume = volume;
        Ok(())
    }
}

fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}
fn validate_gain(value: f32) -> Result<(), AudioError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(invalid("volume", "must be finite and non-negative"))
    }
}
fn validate_fade(fade: Fade) -> Result<(), AudioError> {
    if fade.seconds.is_finite() && fade.seconds >= 0.0 {
        Ok(())
    } else {
        Err(invalid("fade", "must be finite and non-negative"))
    }
}

mod automation;
mod compensation;
mod effects;
mod modulation;
mod preset;
mod routing;
pub use routing::Sidechain;
#[cfg(feature = "wav")]
mod capture;
mod envelope;
mod handles;
mod inspection;
mod loudness;
#[cfg(feature = "analysis")]
mod onset;
pub(crate) mod pcm;
pub use handles::{EffectHandle, EffectTarget};
#[cfg(feature = "analysis")]
mod constant_q;
#[cfg(feature = "convolution")]
pub(crate) mod impulse_response;
mod snapshots;
#[cfg(feature = "analysis")]
mod spectrum;
#[cfg(feature = "convolution")]
pub(crate) use impulse_response::audio_impulse_response_update;

#[cfg(test)]
#[path = "../tests/mixer/control_memory.rs"]
mod memory_tests;
