//! High dynamic range windows. A window on a bus compares the loudest voice
//! under it against its threshold and lowers every voice under it together, so
//! quiet detail stays audible next to a loud event. Levels come from voice and
//! bus controls, because a voice's samples do not exist when the voices before
//! it are summed.

use std::sync::atomic::{AtomicU32, Ordering};

use super::{BusGraph, RenderLimits};

use crate::mixer::topology::BusRoute;

use crate::voice::fade::FadeState;

use crate::{BusHdrInspection, HdrConfig, HdrReleaseMode};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory, BusId};

/// Frames between the levels a window reads. Voices interpolate the gain across
/// them, so window movement does not depend on how a callback cuts its blocks.
const HOP_FRAMES: usize = 32;
/// A reduction this close to its target has arrived, which ends the ramp.
const SETTLED_DB: f32 = 0.001;
const LINEAR_RELEASE_DB: f32 = 10.0;

/// A cleared window lets go of its remaining reduction within one hop.
const LET_GO: HdrConfig = HdrConfig {
    threshold_db: 0.0,
    ratio: 1.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: HdrReleaseMode::Exponential,
};

/// A bus's window as the render last ran it, for the control thread to read.
#[derive(Debug, Default)]
pub struct HdrMeter {
    threshold_db: AtomicU32,
    /// Zero without a window, which no window's ratio can be.
    ratio: AtomicU32,
    reduction_db: AtomicU32,
}

impl HdrMeter {
    fn publish(&self, config: Option<HdrConfig>, reduction_db: f32) {
        let (threshold_db, ratio) =
            config.map_or((0.0, 0.0), |config| (config.threshold_db, config.ratio));
        self.threshold_db
            .store(threshold_db.to_bits(), Ordering::Relaxed);
        self.ratio.store(ratio.to_bits(), Ordering::Relaxed);
        self.reduction_db
            .store(reduction_db.to_bits(), Ordering::Relaxed);
    }
    test_access! {

        pub(crate) fn reset(&self) {
            self.publish(None, 0.0);
        }
    }

    pub fn read(&self, bus: BusId) -> Option<BusHdrInspection> {
        let ratio = f32::from_bits(self.ratio.load(Ordering::Relaxed));
        (ratio != 0.0).then(|| BusHdrInspection {
            bus,
            threshold_db: f32::from_bits(self.threshold_db.load(Ordering::Relaxed)),
            ratio,
            reduction_db: f32::from_bits(self.reduction_db.load(Ordering::Relaxed)),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum WindowGain {
    Unity,
    Steady(f32),
    Ramp,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    config: Option<HdrConfig>,
    reduction_db: f32,
    gain: WindowGain,
}

impl Window {
    const OFF: Self = Self {
        config: None,
        reduction_db: 0.0,
        gain: WindowGain::Unity,
    };

    /// Move through the chunk's hops. `levels` holds what reaches the window at
    /// the end of each hop; `knots` receives the gain at the start of the chunk
    /// and at the end of each hop.
    fn advance(&mut self, hold: bool, frames: usize, rate: u32, levels: &[f32], knots: &mut [f32]) {
        let start = self.reduction_db;
        self.gain = if start == 0.0 {
            WindowGain::Unity
        } else {
            WindowGain::Steady(reduction_gain(start))
        };
        if hold || (self.config.is_none() && start == 0.0) {
            return;
        }
        let config = self.config.unwrap_or(LET_GO);
        knots[0] = reduction_gain(start);
        for hop in 0..hop_count(frames) {
            let seconds = (hop_end(hop, frames) - hop * HOP_FRAMES) as f32 / rate as f32;
            let target = self
                .config
                .map_or(0.0, |config| target_reduction(&config, levels[hop]));
            let next = step(&config, self.reduction_db, target, seconds);
            if next == self.reduction_db {
                knots[hop + 1] = knots[hop];
            } else {
                knots[hop + 1] = reduction_gain(next);
                self.reduction_db = next;
                self.gain = WindowGain::Ramp;
            }
        }
    }

    /// The window's gain at the end of a hop, once it has advanced.
    fn gain_at(&self, knots: &[f32], hop: usize) -> f32 {
        match self.gain {
            WindowGain::Unity => 1.0,
            WindowGain::Steady(gain) => gain,
            WindowGain::Ramp => knots[hop + 1],
        }
    }
}

fn target_reduction(config: &HdrConfig, level: f32) -> f32 {
    if level > 0.0 {
        (20.0 * level.min(f32::MAX).log10() - config.threshold_db).max(0.0)
            * (1.0 - 1.0 / config.ratio)
    } else {
        0.0
    }
}

/// Move a reduction toward `target` in closed form, so a level that holds still
/// lands in the same place however the time is cut into hops.
fn step(config: &HdrConfig, current: f32, target: f32, seconds: f32) -> f32 {
    let next = if target > current {
        approach(current, target, seconds, config.attack_seconds)
    } else {
        match config.release_mode {
            HdrReleaseMode::Exponential => {
                approach(current, target, seconds, config.release_seconds)
            }
            HdrReleaseMode::Linear if config.release_seconds > 0.0 => {
                (current - LINEAR_RELEASE_DB * seconds / config.release_seconds).max(target)
            }
            HdrReleaseMode::Linear => target,
        }
    };
    if (next - target).abs() < SETTLED_DB {
        target
    } else {
        next
    }
}

fn approach(current: f32, target: f32, seconds: f32, time_constant: f32) -> f32 {
    if time_constant > 0.0 {
        target + (current - target) * (-seconds / time_constant).exp()
    } else {
        target
    }
}

fn reduction_gain(reduction_db: f32) -> f32 {
    10.0_f32.powf(-reduction_db / 20.0)
}
test_access! {

/// The value a fade reaches `frames` from now, leaving the fade where it is.
pub(crate) fn fade_after(fade: &FadeState, frames: usize) -> f32 {
    fade.clone()
        .advance_frames(u32::try_from(frames).unwrap_or(u32::MAX))
}
}

fn hop_count(frames: usize) -> usize {
    frames.div_ceil(HOP_FRAMES)
}

fn hop_end(hop: usize, frames: usize) -> usize {
    ((hop + 1) * HOP_FRAMES).min(frames)
}
test_access! {

/// Each hop of a chunk, with the frames from the chunk's start to the hop's end.
pub(crate) fn hop_ends(frames: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..hop_count(frames)).map(move |hop| (hop, hop_end(hop, frames)))
}
}

fn hop_stride(limits: RenderLimits) -> usize {
    hop_count(limits.max_frames) + 1
}
test_access! {

/// One row per bus, one column per hop of the largest chunk.
#[derive(Debug)]
pub(super) struct HopTables {
    knots: DspBuffer<f32>,
    levels: DspBuffer<f32>,
    stride: usize,
}
}

impl HopTables {
    pub(super) fn new(
        buses: usize,
        limits: RenderLimits,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let stride = hop_stride(limits);
        Ok(Self {
            knots: DspBuffer::filled(buses * stride, 1.0, memory)?,
            levels: DspBuffer::filled(buses * stride, 0.0, memory)?,
            stride,
        })
    }

    fn knots(&self, bus: usize) -> &[f32] {
        &self.knots[bus * self.stride..][..self.stride]
    }
}
test_access! {

#[derive(Debug)]
pub(crate) struct HdrWindows {
    windows: DspBuffer<Window>,
    tables: HopTables,
    frames: usize,
    active: bool,
    engaged: bool,
}
}

impl HdrWindows {
    pub(super) fn new(
        buses: usize,
        limits: RenderLimits,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        Ok(Self {
            windows: DspBuffer::filled(buses, Window::OFF, memory)?,
            tables: HopTables::new(buses, limits, memory)?,
            frames: 0,
            active: false,
            engaged: false,
        })
    }

    pub(super) fn install_tables(&mut self, tables: HopTables) {
        self.tables = tables;
    }
    test_access! {

        pub(super) fn reset(&mut self) {
            self.windows.fill(Window::OFF);
            self.active = false;
            self.engaged = false;
        }
    }

    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn chunk_frames(&self) -> usize {
            self.frames
        }
    }

    test_access! {

        /// Whether the pre-pass has work this chunk.
        pub(crate) fn active(&self) -> bool {
            self.active
        }
    }

    test_access! {

        pub(crate) fn config(&self, bus: usize) -> Option<HdrConfig> {
            self.windows[bus].config
        }
    }

    test_access! {

        pub(crate) fn reduction_db(&self, bus: usize) -> f32 {
            self.windows[bus].reduction_db
        }
    }
    test_access! {


        pub(crate) fn restore(&mut self, bus: usize, config: Option<HdrConfig>, reduction_db: f32) {
            let window = &mut self.windows[bus];
            window.config = config;
            window.reduction_db = reduction_db;
            self.active |= config.is_some() || reduction_db != 0.0;
        }
    }

    /// Pair the windows with the routes their voices climb.
    pub(crate) fn along<'a>(&'a self, routes: &'a [BusRoute]) -> VoiceWindows<'a> {
        VoiceWindows {
            windows: self,
            routes,
        }
    }

    pub(crate) fn begin_chunk(&mut self, frames: usize) {
        self.tables.levels.fill(0.0);
        self.frames = frames;
    }

    /// Note a voice's level on its own bus at the end of a hop. The loudest
    /// voice sets the level, not the sum.
    pub(crate) fn observe(&mut self, bus: usize, hop: usize, level: f32) {
        let slot = &mut self.tables.levels[bus * self.tables.stride + hop];
        *slot = slot.max(level);
    }

    fn ramp(&self, bus: usize, samples: &mut [f32], channels: usize) {
        let knots = self.tables.knots(bus);
        for (hop, block) in samples.chunks_mut(HOP_FRAMES * channels).enumerate() {
            let span = (self.frames - hop * HOP_FRAMES).min(HOP_FRAMES) as f32;
            let slope = (knots[hop + 1] - knots[hop]) / span;
            for (frame, values) in block.chunks_exact_mut(channels).enumerate() {
                let gain = knots[hop] + slope * frame as f32;
                for sample in values {
                    *sample *= gain;
                }
            }
        }
    }
}
test_access! {

#[derive(Clone, Copy)]
pub(crate) struct VoiceWindows<'a> {
    windows: &'a HdrWindows,
    routes: &'a [BusRoute],
}
}

impl VoiceWindows<'_> {
    pub(crate) fn engaged(&self) -> bool {
        self.windows.engaged
    }
    test_access! {

        /// Scale one voice's block by every window above its bus. The block starts
        /// at the chunk's first frame and may end before its last.
        pub(crate) fn apply(&self, bus: usize, samples: &mut [f32], channels: usize) {
            let mut index = bus;
            loop {
                match self.windows.windows[index].gain {
                    WindowGain::Unity => {}
                    WindowGain::Steady(gain) => samples.iter_mut().for_each(|sample| *sample *= gain),
                    WindowGain::Ramp => self.windows.ramp(index, samples, channels),
                }
                let Some(parent) = self.routes[index].parent else {
                    return;
                };
                index = parent as usize;
            }
        }
    }
}

impl BusGraph {
    pub(crate) fn set_hdr(&mut self, bus: BusId, config: Option<HdrConfig>) {
        if let Some(index) = self.layout.index(bus) {
            self.hdr.windows[index].config = config;
            self.hdr.active = true;
        }
    }

    /// Run the windows children first, each reading what its children let
    /// through at the same hop.
    pub(crate) fn finish_hdr_chunk(&mut self, sample: u64, frames: usize, rate: u32) {
        let stride = self.hdr.tables.stride;
        let mut active = false;
        let mut engaged = false;
        for position in 0..self.buses.len() {
            let index = self.layout.order[position] as usize;
            let hold = self.paused(self.buses[index].id);
            let tables = &mut self.hdr.tables;
            let window = &mut self.hdr.windows[index];
            window.advance(
                hold,
                frames,
                rate,
                &tables.levels[index * stride..][..stride],
                &mut tables.knots[index * stride..][..stride],
            );
            self.buses[index]
                .meter
                .hdr
                .publish(window.config, window.reduction_db);
            active |= window.config.is_some()
                || window.reduction_db != 0.0
                || window.gain != WindowGain::Unity;
            engaged |= window.gain != WindowGain::Unity;
            let Some(parent) = self.layout.routes[index].parent else {
                continue;
            };
            for (hop, end) in hop_ends(frames) {
                let level = self.hdr.tables.levels[index * stride + hop];
                if level > 0.0 {
                    let gain = self.hdr.windows[index].gain_at(self.hdr.tables.knots(index), hop);
                    let output = level * gain * self.hdr_bus_gain(index, sample, end);
                    self.hdr.observe(parent as usize, hop, output);
                }
            }
        }
        self.hdr.active = active;
        self.hdr.engaged = engaged;
    }

    /// A bus's own gain `frames` into the chunk, without its window.
    fn hdr_bus_gain(&self, index: usize, sample: u64, frames: usize) -> f32 {
        let bus = &self.buses[index];
        let last = sample.saturating_add(frames as u64 - 1);
        let vca = self.layout.routes[index]
            .vca
            .map_or(1.0, |vca| fade_after(&self.vcas[vca as usize].fade, frames));
        let duck = if bus.muted { 0.0 } else { bus.duck_gain };
        // The renderer crosses `last` in this chunk, so a snapshot ramp this
        // triggers is one the bus pass triggers anyway.
        duck * vca
            * fade_after(&bus.fade, frames)
            * bus.gain_automation.value_at(last).unwrap_or(1.0)
            * bus.snapshot.gain_at(last)
    }
}
