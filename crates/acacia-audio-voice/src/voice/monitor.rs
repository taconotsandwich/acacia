use acacia_audio_core::{AudioRenderState, memory::AudioMemoryInternal};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

pub mod delivery;
#[cfg(feature = "test-support")]
pub mod timeline;
#[cfg(not(feature = "test-support"))]
mod timeline;
pub use timeline::AudioVoiceMarker;
pub use timeline::MarkerWriter;
use timeline::PlaybackTimeline;
pub use timeline::RenderProgress;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioVoiceStatus {
    pub state: AudioRenderState,
    pub dsp_sample: u64,
}

impl AudioVoiceStatus {
    pub const fn new(state: AudioRenderState, dsp_sample: u64) -> Self {
        Self { state, dsp_sample }
    }
}

impl AudioVoiceStatus {
    /// The voice has ended and plays no more.
    pub fn is_terminal(&self) -> bool {
        self.state.is_terminal()
    }
}

/// What a voice last put into the mix.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VoiceContribution {
    pub rendered_gain: f32,
    pub peak: f32,
    pub rms: f32,
}

#[derive(Default)]
struct ContributionMeter {
    rendered_gain: AtomicU32,
    peak: AtomicU32,
    rms: AtomicU32,
}

#[derive(Clone)]
pub struct AudioVoiceMonitor(Arc<MonitorData>, Option<Arc<delivery::DeliveryRoute>>);

struct MonitorData {
    status: AtomicU64,
    preset_ready: AtomicBool,
    rewind_requested: AtomicBool,
    contribution: ContributionMeter,
    timeline: PlaybackTimeline,
    effect_meters: [acacia_audio_effects::cost::EffectMeter; acacia_audio_effects::MAX_EFFECTS],
    _delivery_storage: Arc<acacia_audio_core::memory::MemoryReservation>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Default for AudioVoiceMonitor {
    fn default() -> Self {
        Self::new(&[], 48_000, 0.0, 0.0, &acacia_audio_core::AudioMemory::default())
            .expect("unlimited standalone voice monitor")
    }
}

impl std::fmt::Debug for AudioVoiceMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.read().fmt(f)
    }
}

impl PartialEq for AudioVoiceMonitor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The peak and energy of a block. This runs for every voice in every block,
/// and one running float sum cannot vectorize, so it keeps eight.
fn block_levels(samples: &[f32]) -> (f32, f64) {
    const LANES: usize = 8;
    let mut peaks = [0.0_f32; LANES];
    let mut squares = [0.0_f32; LANES];
    let (blocks, remainder) = samples.as_chunks::<LANES>();
    for block in blocks {
        for lane in 0..LANES {
            let value = block[lane].abs();
            peaks[lane] = peaks[lane].max(value);
            squares[lane] += value * value;
        }
    }
    for (lane, sample) in remainder.iter().enumerate() {
        let value = sample.abs();
        peaks[lane] = peaks[lane].max(value);
        squares[lane] += value * value;
    }
    (
        peaks.iter().fold(0.0, |peak, lane| lane.max(peak)),
        squares.iter().map(|lane| f64::from(*lane)).sum(),
    )
}

/// A bad sample must not pin the meter or reach the inspection JSON.
fn store_finite(slot: &AtomicU32, value: f32) {
    let value = if value.is_finite() { value } else { 0.0 };
    slot.store(value.to_bits(), Ordering::Relaxed);
}

impl AudioVoiceMonitor {
    fn from_frames(
        positions: impl ExactSizeIterator<Item = (f64, u32)>,
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<MonitorData>() as u64,
        )?;
        let delivery_storage =
            memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, delivery::storage_bytes())?;
        let timeline = PlaybackTimeline::from_frames(positions, rate, start, offset, memory)?;
        Ok(Self(
            Arc::new(MonitorData {
                status: AtomicU64::new(0),
                preset_ready: AtomicBool::new(true),
                rewind_requested: AtomicBool::new(false),
                contribution: Default::default(),
                effect_meters: std::array::from_fn(|_| Default::default()),
                timeline,
                _delivery_storage: Arc::new(delivery_storage),
                _storage: storage,
            }),
            None,
        ))
    }

    pub fn position_seconds(&self) -> f64 {
        self.0.timeline.position()
    }
    pub fn played_seconds(&self) -> f64 {
        self.0.timeline.played()
    }
    pub fn sustaining(&self) -> bool {
        self.0.timeline.sustaining()
    }
    pub fn read_marker(&self) -> Option<AudioVoiceMarker> {
        self.0.timeline.read_marker()
    }
    pub fn dropped_markers(&self) -> u64 {
        self.0.timeline.dropped()
    }

    pub fn read(&self) -> AudioVoiceStatus {
        let packed = self.0.status.load(Ordering::Acquire);
        let state = acacia_audio_core::engine::render_state_from_code((packed & 15) as u8);
        AudioVoiceStatus {
            state,
            dsp_sample: packed >> 4,
        }
    }
}

#[cfg(test)]
#[path = "../tests/voice/monitor/storage.rs"]
mod storage_tests;

/// What the engine crates do to a monitor as they render, route and seek its
/// voice. The `acacia-audio` script module does not export it, so a script
/// only reads a monitor.
pub trait AudioVoiceMonitorInternal: Sized {
    fn contribution(&self) -> VoiceContribution;

    /// Meter a block on its way out of the voice. `input` is the block before
    /// the voice's gains and `output` the block after them. Peak and RMS take
    /// every channel, and peak falls at a bus meter's rate. Gain is the ratio of
    /// the two blocks' energy, so a silent input leaves it as it was.
    fn record_contribution(&self, input: &[f32], output: &[f32], channels: usize, sample_rate: u32);

    /// This voice puts nothing into the mix right now.
    fn clear_contribution(&self);

    /// The writer of the marker queue, once, while no delivery route holds it.
    fn take_marker_writer(&self) -> Option<MarkerWriter>;

    fn rebase(&self, position: f64, offset: f64);

    fn record_progress(&self, progress: RenderProgress, writer: Option<&mut MarkerWriter>);

    fn route_delivery(&mut self, queue: delivery::DeliveryQueue);

    /// Routes the monitor of a voice built before it had a route. That voice
    /// already holds the only marker writer, which moves to the route here, so
    /// the markers it defers still reach the monitor and reach it once.
    fn route_voice_delivery(&mut self, queue: delivery::DeliveryQueue, held: &mut Option<MarkerWriter>);

    fn effect_meters(&self) -> &[acacia_audio_effects::cost::EffectMeter; acacia_audio_effects::MAX_EFFECTS];

    fn from_cues(
        cues: &[acacia_audio_core::AudioCue],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError>;

    fn new(
        markers: &[f32],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError>;

    fn preset_ready(&self) -> bool;

    /// Ask the game side to reopen this voice's stream from its start.
    fn request_rewind(&self);

    fn take_rewind(&self) -> bool;

    fn update(&self, state: AudioRenderState, sample: u64);

    fn set_preset_ready(&self, ready: bool);
}

impl AudioVoiceMonitorInternal for AudioVoiceMonitor {
    fn contribution(&self) -> VoiceContribution {
        let meter = &self.0.contribution;
        VoiceContribution {
            rendered_gain: f32::from_bits(meter.rendered_gain.load(Ordering::Relaxed)),
            peak: f32::from_bits(meter.peak.load(Ordering::Relaxed)),
            rms: f32::from_bits(meter.rms.load(Ordering::Relaxed)),
        }
    }

    fn record_contribution(&self, input: &[f32], output: &[f32], channels: usize, sample_rate: u32) {
        let meter = &self.0.contribution;
        let frames = output.len() / channels;
        let decay = acacia_audio_core::units::meter_peak_decay(frames, sample_rate);
        let held = f32::from_bits(meter.peak.load(Ordering::Relaxed)) * decay;
        let (peak, energy_out) = block_levels(output);
        let (_, energy_in) = block_levels(input);
        store_finite(&meter.peak, peak.max(held));
        store_finite(&meter.rms, (energy_out / output.len().max(1) as f64).sqrt() as f32);
        if energy_in > 0.0 {
            store_finite(&meter.rendered_gain, (energy_out / energy_in).sqrt() as f32);
        }
    }

    fn clear_contribution(&self) {
        let meter = &self.0.contribution;
        for value in [&meter.rendered_gain, &meter.peak, &meter.rms] {
            value.store(0, Ordering::Relaxed);
        }
    }

    fn take_marker_writer(&self) -> Option<MarkerWriter> {
        if self.1.is_some() {
            return None;
        }
        self.0.timeline.take_marker_writer()
    }

    fn rebase(&self, position: f64, offset: f64) {
        self.0.timeline.rebase(position, offset);
    }

    fn record_progress(&self, progress: RenderProgress, writer: Option<&mut MarkerWriter>) {
        if self.1.is_some() {
            self.defer_progress(progress);
            return;
        }
        self.0.timeline.record(progress, writer);
    }

    fn route_delivery(&mut self, queue: delivery::DeliveryQueue) {
        self.attach_delivery(queue, &mut None);
    }

    fn route_voice_delivery(&mut self, queue: delivery::DeliveryQueue, held: &mut Option<MarkerWriter>) {
        self.attach_delivery(queue, held);
    }

    fn effect_meters(&self) -> &[acacia_audio_effects::cost::EffectMeter; acacia_audio_effects::MAX_EFFECTS] {
        &self.0.effect_meters
    }

    fn from_cues(
        cues: &[acacia_audio_core::AudioCue],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::from_frames(
            cues.iter()
                .enumerate()
                .map(|(index, cue)| (cue.frame as f64, index as u32)),
            rate,
            start,
            offset,
            memory,
        )
    }

    fn new(
        markers: &[f32],
        rate: u32,
        start: f64,
        offset: f64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::from_frames(
            markers
                .iter()
                .enumerate()
                .map(|(index, position)| ((f64::from(*position) * f64::from(rate)).round(), index as u32)),
            rate,
            start,
            offset,
            memory,
        )
    }

    fn preset_ready(&self) -> bool {
        self.0.preset_ready.load(Ordering::Acquire)
    }

    /// Ask the game side to reopen this voice's stream from its start.
    fn request_rewind(&self) {
        self.0.rewind_requested.store(true, Ordering::Release);
    }

    fn take_rewind(&self) -> bool {
        self.0.rewind_requested.load(Ordering::Relaxed) && self.0.rewind_requested.swap(false, Ordering::AcqRel)
    }

    fn update(&self, state: AudioRenderState, sample: u64) {
        if self.defer_status(state, sample) {
            return;
        }
        let next = (sample.min(u64::MAX >> 4) << 4) | state as u64;
        let mut current = self.0.status.load(Ordering::Acquire);
        loop {
            let old_state = current & 15;
            if acacia_audio_core::engine::render_state_from_code(old_state as u8).is_terminal()
                || old_state == state as u64
            {
                return;
            }
            match self
                .0
                .status
                .compare_exchange(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return,
                Err(observed) => current = observed,
            }
        }
    }

    fn set_preset_ready(&self, ready: bool) {
        self.0.preset_ready.store(ready, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "../tests/voice/processed_loop_markers.rs"]
mod processed_loop_markers_tests;

#[cfg(test)]
#[path = "../tests/voice/monitor/position.rs"]
mod position_tests;
