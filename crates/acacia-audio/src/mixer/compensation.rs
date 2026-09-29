use super::graph::BusGraph;
use super::state::ActiveVoice;
use super::topology::{GraphLayout, MAX_BUSES};
use super::voice_table::{MAX_PHYSICAL_VOICES, VoiceTable};
use crate::voice::routing::MAX_VOICE_SENDS;
use crate::{AudioError, BusId, SendTap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

mod delay;
use delay::{DelayLine, RouteKey};

pub(crate) struct MixBuffers<'a> {
    pub input: &'a [f32],
    pub output: &'a mut [f32],
    pub gain: f32,
}

impl MixBuffers<'_> {
    fn direct(self) {
        for (input, output) in self.input.iter().zip(self.output) {
            *output += input * self.gain;
        }
    }
}

const VOICE_ROUTES: usize = MAX_VOICE_SENDS + 1;
const MAX_MEMORY_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum LatencyCompensationState {
    #[default]
    Disabled,
    Pending,
    Active,
    BudgetExceeded,
    FormatMismatch,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyCompensationStatus {
    pub state: LatencyCompensationState,
    pub budget_frames: u32,
    pub required_frames: u32,
}

#[derive(Debug)]
pub(crate) struct CompensationMeter {
    budget: u32,
    value: AtomicU64,
}

impl CompensationMeter {
    pub fn read(&self) -> LatencyCompensationStatus {
        let value = self.value.load(Ordering::Acquire);
        let state = match value >> 32 {
            1 => LatencyCompensationState::Pending,
            2 => LatencyCompensationState::Active,
            3 => LatencyCompensationState::BudgetExceeded,
            4 => LatencyCompensationState::FormatMismatch,
            _ => LatencyCompensationState::Disabled,
        };
        LatencyCompensationStatus {
            state,
            budget_frames: if state == LatencyCompensationState::Disabled {
                0
            } else {
                self.budget
            },
            required_frames: value as u32,
        }
    }

    fn report(&self, state: LatencyCompensationState, required: usize) {
        let required = u32::try_from(required).unwrap_or(u32::MAX);
        self.value.store(
            ((state as u64) << 32) | u64::from(required),
            Ordering::Release,
        );
    }
}

/// Prepared off the render thread. A fixed total frame budget keeps output
/// timing independent of which voices are currently playing.
#[derive(Debug)]
pub struct LatencyCompensation {
    pub(crate) meter: Arc<CompensationMeter>,
    memory: Box<[f32]>,
    lines: Box<[DelayLine]>,
    channels: usize,
    spatial_rendered: bool,
    sample_rate: u32,
    stride: usize,
    voice_count: usize,
    bus_count: usize,
    send_count: usize,
    downstream: [usize; MAX_BUSES],
    path: [usize; MAX_BUSES],
    active: bool,
    enabled: bool,
}

impl LatencyCompensation {
    pub(crate) fn new(
        frames: u32,
        speakers: &crate::SpeakerLayout,
        sample_rate: u32,
        voices: usize,
        layout: &GraphLayout,
    ) -> Result<Box<Self>, AudioError> {
        let channels = speakers.channels();
        let invalid = || AudioError::InvalidParameter {
            name: "latency_compensation",
            reason: "delay buffers exceed the 256 MiB allocation limit",
        };
        let voices = voices.clamp(1, MAX_PHYSICAL_VOICES);
        let count = voices * VOICE_ROUTES + layout.routes.len() + layout.sends.len();
        let stride = (frames as usize)
            .checked_mul(channels)
            .ok_or_else(invalid)?;
        let samples = stride.checked_mul(count).ok_or_else(invalid)?;
        if samples > MAX_MEMORY_BYTES / size_of::<f32>() {
            return Err(invalid());
        }
        let mut memory = Vec::new();
        memory.try_reserve_exact(samples).map_err(|_| invalid())?;
        memory.resize(samples, 0.0);
        Ok(Box::new(Self {
            meter: Arc::new(CompensationMeter {
                budget: frames,
                value: AtomicU64::new((LatencyCompensationState::Pending as u64) << 32),
            }),
            memory: memory.into_boxed_slice(),
            lines: (0..count).map(|_| DelayLine::default()).collect(),
            channels,
            spatial_rendered: speakers.speakers().is_some(),
            sample_rate,
            stride,
            voice_count: voices,
            bus_count: layout.routes.len(),
            send_count: layout.sends.len(),
            downstream: [0; MAX_BUSES],
            path: [0; MAX_BUSES],
            active: false,
            enabled: true,
        }))
    }

    pub(crate) fn disable(&mut self) {
        self.enabled = false;
        self.active = false;
        self.meter.report(LatencyCompensationState::Disabled, 0);
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
    }

    pub(crate) fn skip_voice(&mut self, slot: usize, route: usize) {
        if self.active {
            self.lines[slot * VOICE_ROUTES + route].reset();
        }
    }

    pub(crate) fn skip_bus(&mut self, route: usize) {
        if self.active {
            self.lines[self.voice_count * VOICE_ROUTES + route].reset();
        }
    }

    pub(crate) fn prepare(
        &mut self,
        graph: &BusGraph,
        voices: &VoiceTable,
        channels: usize,
        rate: u32,
    ) {
        if !self.enabled {
            return;
        }
        if self.channels != channels
            || self.sample_rate != rate
            || self.bus_count != graph.buses.len()
            || self.send_count != graph.layout.sends.len()
            || voices.slots().iter().flatten().any(|voice| {
                voice
                    .physical_slot
                    .is_some_and(|slot| slot >= self.voice_count)
            })
        {
            self.active = false;
            self.reset();
            self.meter
                .report(LatencyCompensationState::FormatMismatch, 0);
            return;
        }
        for slot in 0..self.voice_count {
            let voice = voices
                .slots()
                .iter()
                .flatten()
                .find(|voice| voice.physical_slot == Some(slot));
            for route in 0..VOICE_ROUTES {
                if voice.is_none_or(|voice| route > 0 && voice.sends[route - 1].is_none()) {
                    self.lines[slot * VOICE_ROUTES + route].reset();
                }
            }
        }
        for (slot, send) in graph.layout.sends.iter().enumerate() {
            if send.is_none() {
                self.lines[self.voice_count * VOICE_ROUTES + self.bus_count + slot].reset();
            }
        }
        for &index in graph.layout.order[..self.bus_count].iter().rev() {
            let index = index as usize;
            let route = graph.layout.routes[index];
            let mut downstream = route.parent.map_or(0, |parent| self.path[parent as usize]);
            for send in graph.layout.sends.iter().flatten() {
                if send.source as usize == index && send.level > 0.0 {
                    downstream = downstream.max(self.path[send.target as usize]);
                }
            }
            self.downstream[index] = downstream;
            self.path[index] =
                downstream.saturating_add(graph.buses[index].effects.latency_frames());
        }
        let mut required = self.path[..self.bus_count]
            .iter()
            .copied()
            .max()
            .unwrap_or(0);
        for voice in voices
            .slots()
            .iter()
            .flatten()
            .filter(|voice| voice.physical_slot.is_some())
        {
            let latency = self.voice_latency(voice);
            let bus = graph.layout.index(voice.bus).unwrap_or(0);
            required = required.max(latency.saturating_add(self.path[bus]));
            for send in voice.sends.iter().flatten() {
                if let Some(bus) = graph.layout.index(send.bus) {
                    required = required.max(latency.saturating_add(self.path[bus]));
                }
            }
        }
        let active = required <= self.meter.budget as usize;
        if active != self.active {
            self.reset();
        }
        self.active = active;
        self.meter.report(
            if active {
                LatencyCompensationState::Active
            } else {
                LatencyCompensationState::BudgetExceeded
            },
            required,
        );
    }

    fn voice_latency(&self, voice: &ActiveVoice) -> usize {
        let spatial =
            if self.spatial_rendered && voice.ambisonic.is_none() && voice.spatial.is_some() {
                voice
                    .spatializer
                    .as_ref()
                    .map_or(0, |renderer| renderer.latency_frames())
            } else {
                0
            };
        voice.effects.latency_frames().saturating_add(spatial)
    }

    pub(crate) fn voice_tail(&self, voice: &ActiveVoice, layout: &GraphLayout) -> usize {
        if !self.active {
            return 0;
        }
        let latency = self.voice_latency(voice);
        let delay = |bus: BusId| {
            let index = layout.index(bus).unwrap_or(0);
            (self.meter.budget as usize).saturating_sub(latency.saturating_add(self.path[index]))
        };
        voice
            .sends
            .iter()
            .flatten()
            .map(|send| delay(send.bus))
            .fold(delay(voice.bus), usize::max)
    }

    pub(crate) fn mix_voice(
        &mut self,
        slot: usize,
        route: usize,
        voice: &ActiveVoice,
        bus: usize,
        buffers: MixBuffers<'_>,
    ) {
        let delay = (self.meter.budget as usize)
            .saturating_sub(self.voice_latency(voice).saturating_add(self.path[bus]));
        let tap = voice
            .sends
            .get(route.wrapping_sub(1))
            .and_then(|s| *s)
            .map_or(0, |send| if send.tap == SendTap::PreFader { 1 } else { 2 });
        self.mix(
            slot * VOICE_ROUTES + route,
            RouteKey {
                owner: voice.id.0,
                target: bus as u32,
                tap,
                epoch: voice.routing_epoch,
            },
            delay,
            buffers,
        );
    }

    pub(crate) fn mix_bus(
        &mut self,
        route: usize,
        source_bus: usize,
        target_bus: usize,
        tap: u8,
        buffers: MixBuffers<'_>,
    ) {
        let delay = self.downstream[source_bus].saturating_sub(self.path[target_bus]);
        self.mix(
            self.voice_count * VOICE_ROUTES + route,
            RouteKey {
                owner: source_bus as u32,
                target: target_bus as u32,
                tap,
                epoch: 0,
            },
            delay,
            buffers,
        );
    }

    fn mix(&mut self, route: usize, key: RouteKey, delay: usize, buffers: MixBuffers<'_>) {
        if !self.active {
            buffers.direct();
            return;
        }
        let start = route * self.stride;
        self.lines[route].mix(
            &mut self.memory[start..start + self.stride],
            key,
            delay * self.channels,
            buffers,
        );
    }
}
