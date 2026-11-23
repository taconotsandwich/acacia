//! The paths a voice reaches a listener by beside the one it renders on. Each
//! physical voice keeps a mono delay line, written from the voice's signal after
//! its effects and read once per tap into the block its gains just produced.
//!
//! Everything here is sized when its storage is built, off the audio thread.
//! Taps change only at commands and advance by the frame, so what they render
//! does not depend on how a callback is cut into blocks.

use acacia_audio_dsp::VoicePathInternal;
use acacia_audio_dsp::VoicePathsInternal;
use serde::{Deserialize, Serialize};

use super::*;
use acacia_audio_dsp::spatial::listeners::ListenerMix;
use acacia_audio_dsp::spatial::listeners::listener_gain;
use acacia_audio_dsp::spatial::occlusion::OcclusionFilter;
use acacia_audio_dsp::spatial::paths::VoicePath;
use acacia_audio_dsp::spatial::paths::VoiceTap;
use acacia_audio_dsp::spatial::paths::accumulate;
use acacia_audio_dsp::spatial::speaker_output::SpeakerOutput;

use crate::spatial::voice::SpatialVoiceState;

use crate::ModulationTarget;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_dsp::ListenerState;
use acacia_audio_dsp::OcclusionParams;

#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
mod checkpoint;
pub use checkpoint::RecordedReflections;

/// Delay moves at most this many frames per frame, a dyadic step, so a tap whose
/// path changes glides there without a click.
const DELAY_SLEW: f32 = 0.125;
/// A tap fades in or out in this much of a unit per frame.
const LEVEL_STEP: f32 = 1.0 / 256.0;
const MAX_PANNED_CHANNELS: usize = 18;
const MAX_LIMIT: u32 = 1 << 24;

/// What storage is built to hold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReflectionLimits {
    /// Physical voices, each with a delay line.
    pub slots: u32,
    /// Voices with taps at once.
    pub entries: u32,
    /// The longest delay a line can read.
    pub delay_frames: u32,
    /// Taps a line renders at once, those fading out included.
    pub taps: u32,
    /// The longest block the mixer renders.
    pub max_frames: u32,
}

impl ReflectionLimits {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            let positive = [self.slots, self.entries, self.taps, self.max_frames];
            if positive
                .iter()
                .chain([&self.delay_frames])
                .any(|value| *value > MAX_LIMIT)
                || positive.contains(&0)
            {
                return Err(AudioError::InvalidParameter {
                    name: "reflection limits",
                    reason: "must be positive and within the addressable range",
                });
            }
            Ok(())
        }
    }
}

#[derive(Debug)]
struct VoiceEntry {
    voice: VoiceId,
    taps: Box<[VoiceTap]>,
}
test_access! {

#[derive(Debug)]
struct TapState {
    id: u32,
    listener: u8,
    path: VoicePath,
    delay: f32,
    target_delay: f32,
    level: f32,
    target_level: f32,
    occlusion: Option<OcclusionParams>,
    filter: OcclusionFilter,
}
}

impl TapState {
    fn audible(&self) -> bool {
        self.level > 0.0 || self.target_level > 0.0
    }

    /// Reconfiguring only on a change keeps the filter's memory.
    fn configure_filter(&mut self, occlusion: OcclusionParams, sample_rate: u32) {
        if self.occlusion != Some(occlusion) {
            self.filter.configure(occlusion, sample_rate);
            self.occlusion = Some(occlusion);
        }
    }
}

fn step_towards(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

/// One physical voice's delay line and the taps reading it.
#[derive(Debug)]
struct ReflectionLine {
    voice: Option<VoiceId>,
    /// The storage generation these taps were loaded from.
    seen: u64,
    /// Whether anything was written since the line was bound.
    written: bool,
    samples: DspBuffer<f32>,
    write: usize,
    taps: DspVec<TapState>,
}

impl ReflectionLine {
    fn new(frames: usize, taps: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let mut states = DspVec::retaining_capacity();
        let growth = states.prepare_growth(taps, memory)?;
        states.commit_growth(growth);
        Ok(Self {
            voice: None,
            seen: 0,
            written: false,
            samples: DspBuffer::filled(frames, 0.0, memory)?,
            write: 0,
            taps: states,
        })
    }

    fn rebind(&mut self, voice: Option<VoiceId>) {
        if self.written {
            self.samples.fill(0.0);
            self.written = false;
        }
        self.taps.clear();
        self.voice = voice;
        self.seen = 0;
    }
    test_access! {

        /// Bring the taps in line with `taps`. A tap that stays keeps its state and
        /// glides, one that left fades out. A line with no sound yet has nothing to
        /// click on, so its new taps start at full level.
        fn load(&mut self, taps: &[VoiceTap], max_delay: u32) {
            for state in self.taps.iter_mut() {
                state.target_level = 0.0;
            }
            let level = if self.written { 0.0 } else { 1.0 };
            for tap in taps {
                let target_delay = tap.delay_frames.min(max_delay) as f32;
                if let Some(state) = self.taps.iter_mut().find(|state| state.id == tap.id) {
                    state.listener = tap.listener;
                    state.path = tap.path;
                    state.target_delay = target_delay;
                    state.target_level = 1.0;
                } else if self.taps.len() < self.taps.capacity() {
                    self.taps.push_reserved(TapState {
                        id: tap.id,
                        listener: tap.listener,
                        path: tap.path,
                        delay: target_delay,
                        target_delay,
                        level,
                        target_level: 1.0,
                        occlusion: None,
                        filter: OcclusionFilter::default(),
                    });
                }
            }
        }
    }

    /// How long the taps outlast the source. It reads only what commands set, so
    /// where a voice ends does not depend on how its blocks were cut.
    fn tail_frames(&self) -> usize {
        self.taps
            .iter()
            .filter(|tap| tap.target_level > 0.0)
            .map(|tap| tap.target_delay as usize)
            .max()
            .unwrap_or(0)
    }

    /// Move `old`'s contents here, newest sample directly behind the write point.
    fn take_over(&mut self, old: &mut Self) {
        self.voice = old.voice;
        self.seen = 0;
        self.written = old.written;
        self.write = 0;
        if old.written {
            let (new_frames, old_frames) = (self.samples.len(), old.samples.len());
            for back in 1..=old_frames.min(new_frames) {
                self.samples[new_frames - back] =
                    old.samples[(old.write + old_frames - back) % old_frames];
            }
        }
        for tap in old.taps.drain() {
            self.taps.push_reserved(tap);
        }
    }

    /// The voice's block as one signal, level with what the direct path pans.
    fn write_block(
        &mut self,
        voice: &ActiveVoice,
        shape: RenderCallbackShape,
        scratch: &RenderScratch,
        speaker_output: Option<&SpeakerOutput>,
    ) {
        let mono_source = voice.mix_matrix.is_none() && voice.mix_input_channels() == 1;
        let normalizer = if mono_source {
            speaker_output.map_or(1.0, |layout| {
                layout.mono_normalizer(voice.default_mix_matrix.as_deref(), shape.channels)
            })
        } else {
            1.0
        };
        let frames = self.samples.len();
        let mut write = self.write;
        for input in scratch.channel_matched[..shape.sample_count].chunks_exact(shape.channels) {
            self.samples[write] = if let Some([left, right]) = shape.stereo_pair {
                (input[left] + input[right]) * 0.5
            } else if let Some(layout) = speaker_output {
                layout.mono(input) * normalizer
            } else {
                input.iter().sum::<f32>() / shape.channels as f32
            };
            write += 1;
            if write == frames {
                write = 0;
            }
        }
        self.written = true;
    }
}

/// `delay` frames behind `position`, between samples when it is not whole.
fn read_delayed(samples: &[f32], position: usize, delay: f32) -> f32 {
    let frames = samples.len();
    let whole = delay as usize;
    let mut index = position + frames - whole;
    if index >= frames {
        index -= frames;
    }
    let sample = samples[index];
    let fraction = delay - whole as f32;
    if fraction == 0.0 {
        return sample;
    }
    let earlier = samples[if index == 0 { frames - 1 } else { index - 1 }];
    sample + (earlier - sample) * fraction
}

/// Where a listener hears `source` from: an azimuth, and a direction in the
/// listener's own axes. The same reading of a pose the direct path makes.
fn heard_from(listener: &ListenerState, source: glam::Vec3) -> (f32, glam::Vec3) {
    let direction = (source.as_dvec3() - listener.position.as_dvec3()).normalize_or_zero();
    let forward = listener.forward.as_dvec3().normalize_or_zero();
    let right = forward.cross(listener.up.as_dvec3()).normalize_or_zero();
    let up = right.cross(forward).normalize_or_zero();
    let azimuth = direction.dot(right).atan2(direction.dot(forward)) as f32;
    let local = glam::Vec3::new(
        direction.dot(right) as f32,
        direction.dot(up) as f32,
        direction.dot(forward) as f32,
    );
    (azimuth, local.try_normalize().unwrap_or(glam::Vec3::Z))
}

/// What a tap adds to each channel per unit of signal, panned by the law the
/// direct path uses when it pans. A listener no longer selected adds nothing.
fn channel_gains(
    tap: &TapState,
    spatial: &PreparedSpatialParams,
    listeners: &ListenerSet,
    mix: &ListenerMix<'_>,
    shape: RenderCallbackShape,
    speaker_output: Option<&SpeakerOutput>,
) -> [f32; MAX_PANNED_CHANNELS] {
    let mut gains = [0.0; MAX_PANNED_CHANNELS];
    let slot = usize::from(tap.listener);
    let selected = mix.iter().find(|(index, _, _)| *index == slot);
    let (Some(listener), Some((_, _, weight))) = (listeners.get(slot), selected) else {
        return gains;
    };
    let heard = tap.path.listener(listener);
    let gain = weight * heard.volume * listener_gain(&heard, spatial);
    let (azimuth, direction) = heard_from(&heard.state, spatial.position);
    if let Some([left, right]) = shape.stereo_pair {
        let (left_gain, right_gain) = constant_power_pan(azimuth.sin().clamp(-1.0, 1.0).asin());
        gains[left] = left_gain * gain;
        gains[right] = right_gain * gain;
    } else if let Some(layout) = speaker_output {
        gains = layout.panner.gains(direction).map(|panned| panned * gain);
    } else {
        gains[..shape.channels.min(MAX_PANNED_CHANNELS)].fill(gain);
    }
    gains
}

/// Everything the mixer holds for taps. It is present only once a room update
/// or an emitter needed it, so a scene that uses neither renders as if none of
/// this existed.
#[derive(Debug)]
pub struct ReflectionStorage {
    limits: ReflectionLimits,
    entries: DspVec<VoiceEntry>,
    lines: DspBuffer<ReflectionLine>,
    /// Per frame of a block, the voice's gain before and after its fader.
    envelope: DspBuffer<[f32; 2]>,
    /// Moves when any voice's taps change, so idle blocks look nothing up.
    generation: u64,
}

impl ReflectionStorage {
    pub(crate) fn limits(&self) -> ReflectionLimits {
        self.limits
    }

    pub(in crate::mixer::state) fn fits(&self, slots: usize, max_frames: usize) -> bool {
        self.lines.len() >= slots && self.envelope.len() >= max_frames
    }

    pub(in crate::mixer::state) fn covers(&self, other: &Self) -> bool {
        self.limits.covers(&other.limits)
    }

    pub(in crate::mixer::state) fn take_over(&mut self, old: &mut Self) {
        for entry in old.entries.drain() {
            self.entries.push_reserved(entry);
        }
        for (line, old) in self.lines.iter_mut().zip(old.lines.iter_mut()) {
            line.take_over(old);
        }
    }

    pub(in crate::mixer::state) fn is_full(&self) -> bool {
        self.entries.len() >= self.entries.capacity()
    }

    pub(in crate::mixer::state) fn voices(&self) -> impl Iterator<Item = &VoiceId> {
        self.entries.iter().map(|entry| &entry.voice)
    }

    /// Replace a voice's taps. `spare` is an entry whose voice has gone, for a
    /// full table to give up. Returns the entry this displaced and the taps it
    /// did not keep, which the caller retires.
    #[allow(clippy::type_complexity)]
    pub(in crate::mixer::state) fn set_voice_taps(
        &mut self,
        voice: VoiceId,
        taps: Box<[VoiceTap]>,
        live: bool,
        spare: Option<VoiceId>,
    ) -> (Option<(VoiceId, Box<[VoiceTap]>)>, Option<Box<[VoiceTap]>>) {
        self.generation += 1;
        let existing = self.entries.iter().position(|entry| entry.voice == voice);
        match existing {
            Some(index) if taps.is_empty() => {
                let entry = self.entries.swap_remove(index);
                (Some((voice, entry.taps)), Some(taps))
            }
            Some(index) => {
                let old = std::mem::replace(&mut self.entries[index].taps, taps);
                (Some((voice, old)), None)
            }
            None if taps.is_empty() || !live => (None, Some(taps)),
            None if !self.is_full() => {
                self.entries.push_reserved(VoiceEntry { voice, taps });
                (None, None)
            }
            None => {
                let index = spare
                    .and_then(|spare| self.entries.iter().position(|entry| entry.voice == spare));
                let Some(index) = index else {
                    return (None, Some(taps));
                };
                let old = std::mem::replace(&mut self.entries[index], VoiceEntry { voice, taps });
                (Some((old.voice, old.taps)), None)
            }
        }
    }

    fn sync(&mut self, spatial_voices: &[SpatialVoiceState]) {
        let delay_frames = self.limits.delay_frames;
        for (line, spatial) in self.lines.iter_mut().zip(spatial_voices) {
            if line.voice != spatial.voice {
                line.rebind(spatial.voice);
            }
            if line.seen == self.generation {
                continue;
            }
            line.seen = self.generation;
            if let Some(voice) = line.voice {
                let entry = self.entries.iter().find(|entry| entry.voice == voice);
                line.load(entry.map_or(&[], |entry| &entry.taps), delay_frames);
            }
        }
    }

    pub(super) fn voice_tail(&self, voice: &ActiveVoice) -> usize {
        voice
            .physical_slot
            .and_then(|slot| self.lines.get(slot))
            .filter(|line| line.voice == Some(voice.id))
            .map_or(0, ReflectionLine::tail_frames)
    }

    pub(super) fn pass(&mut self, slot: usize) -> Option<ReflectionPass<'_>> {
        Some(ReflectionPass {
            line: self.lines.get_mut(slot)?,
            envelope: &mut self.envelope,
        })
    }
}

impl MixerEngine {
    /// Physical voices are chosen, so each line can follow its voice.
    pub(super) fn sync_reflections(&mut self) {
        if let Some(reflections) = self.reflections.as_deref_mut() {
            reflections.sync(&self.spatial_voices);
        }
    }
}

/// One voice's turn in one block.
pub(super) struct ReflectionPass<'a> {
    line: &'a mut ReflectionLine,
    envelope: &'a mut [[f32; 2]],
}

impl ReflectionPass<'_> {
    /// Read what the voice's gains are about to do to this block, so a stop or a
    /// fade takes the reflections with it. It runs copies of the fades and of
    /// `gains::apply_fader`'s arithmetic, because the real ones advance once.
    pub(super) fn prepare(
        self,
        voice: &ActiveVoice,
        shape: RenderCallbackShape,
        scratch: &RenderScratch,
    ) -> Self {
        if self.line.taps.is_empty() {
            return self;
        }
        let mut fade = voice.fade.clone();
        let mut seek_ramp = voice.seek_ramp.clone();
        let mut volume_fade = voice.volume_fade.clone();
        let mut ducking_fade = voice.ducking_fade.clone();
        let mut ducking_sample = voice.ducking_sample;
        let mut modulators = voice.modulators;
        let volume_modulated = voice
            .modulators
            .iter()
            .flatten()
            .any(|modulator| modulator.target() == ModulationTarget::Volume);
        for (frame, gains) in self.envelope[..shape.frames].iter_mut().enumerate() {
            let pre_fader = fade.advance() * seek_ramp.advance();
            let sample = shape.dsp_sample.saturating_add(frame as u64);
            let base = f64::from(volume_fade.advance())
                * f64::from(voice.gain_automation.value_at(sample).unwrap_or(1.0));
            let volume = if volume_modulated {
                crate::voice::modulation::evaluate(
                    &mut modulators,
                    ModulationTarget::Volume,
                    base,
                    shape.sample_rate,
                    &scratch.sidechain_inputs,
                    frame,
                )
            } else {
                base
            }
            .clamp(0.0, f64::from(f32::MAX)) as f32;
            let ducked = sample.saturating_add(1);
            let elapsed = ducked
                .saturating_sub(ducking_sample)
                .min(u64::from(u32::MAX)) as u32;
            ducking_sample = ducking_sample.max(ducked);
            let ducking = ducking_fade.advance_frames(elapsed);
            *gains = [pre_fader, pre_fader * volume * ducking];
        }
        self
    }

    /// Add every tap to the block the voice's gains produced. Voices a tap cannot
    /// place, or a soundfield that spatializes itself, have no line to feed.
    pub(super) fn mix(
        self,
        voice: &ActiveVoice,
        shape: RenderCallbackShape,
        listeners: &ListenerSet,
        scratch: &mut RenderScratch,
    ) {
        let Some(spatial) = voice.spatial.as_ref().filter(|_| voice.ambisonic.is_none()) else {
            return;
        };
        let Self { line, envelope } = self;
        let speaker_output = scratch
            .speaker_output
            .as_ref()
            .filter(|layout| layout.channels == shape.channels);
        line.write_block(voice, shape, scratch, speaker_output);
        let start = line.write;
        let frames = line.samples.len();
        if !line.taps.is_empty() {
            let routed = voice.paths.listeners(listeners);
            let mix = routed
                .as_ref()
                .unwrap_or(listeners)
                .select(voice.listeners, spatial.position);
            let channels = shape.channels.min(MAX_PANNED_CHANNELS);
            let samples = &line.samples;
            for tap in line.taps.iter_mut() {
                let gains = channel_gains(tap, spatial, listeners, &mix, shape, speaker_output);
                tap.configure_filter(
                    accumulate(tap.path.occlusion, spatial.occlusion),
                    shape.sample_rate,
                );
                let mut position = start;
                for (frame, [pre_fader, post_fader]) in
                    envelope.iter().enumerate().take(shape.frames)
                {
                    tap.delay = step_towards(tap.delay, tap.target_delay, DELAY_SLEW);
                    tap.level = step_towards(tap.level, tap.target_level, LEVEL_STEP);
                    let delayed = read_delayed(samples, position, tap.delay);
                    let signal = tap.filter.process(delayed, 0) * tap.level;
                    let at = frame * shape.channels;
                    for (channel, gain) in gains.iter().enumerate().take(channels) {
                        let value = signal * gain;
                        scratch.processed[at + channel] += value * post_fader;
                        if let Some(sample) = scratch.pre_fader.get_mut(at + channel) {
                            *sample += value * pre_fader;
                        }
                    }
                    position += 1;
                    if position == frames {
                        position = 0;
                    }
                }
            }
            line.taps.retain(|tap| tap.audible());
        }
        line.write = (start + shape.frames) % frames;
    }
}

#[cfg(test)]
#[path = "../../../tests/mixer/reflection_storage.rs"]
mod tests;

pub trait ReflectionLimitsInternal: Sized {
    fn covers(&self, other: &Self) -> bool;

    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(dead_code)
    )]
    fn union(&self, other: &Self) -> Self;
}

impl ReflectionLimitsInternal for ReflectionLimits {
    fn covers(&self, other: &Self) -> bool {
        self.slots >= other.slots
            && self.entries >= other.entries
            && self.delay_frames >= other.delay_frames
            && self.taps >= other.taps
            && self.max_frames >= other.max_frames
    }

    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(dead_code)
    )]
    fn union(&self, other: &Self) -> Self {
        Self {
            slots: self.slots.max(other.slots),
            entries: self.entries.max(other.entries),
            delay_frames: self.delay_frames.max(other.delay_frames),
            taps: self.taps.max(other.taps),
            max_frames: self.max_frames.max(other.max_frames),
        }
    }
}

pub trait ReflectionStorageInternal: Sized {
    fn new(limits: ReflectionLimits, memory: &AudioMemory) -> Result<Self, AudioError>;
}

impl ReflectionStorageInternal for ReflectionStorage {
    fn new(limits: ReflectionLimits, memory: &AudioMemory) -> Result<Self, AudioError> {
        limits.validate()?;
        let frames = limits.delay_frames as usize + 1 + limits.max_frames as usize;
        let mut entries = DspVec::retaining_capacity();
        let growth = entries.prepare_growth(limits.entries as usize, memory)?;
        entries.commit_growth(growth);
        Ok(Self {
            limits,
            entries,
            lines: DspBuffer::try_from_fn(limits.slots as usize, memory, |_| {
                ReflectionLine::new(frames, limits.taps as usize, memory)
            })?,
            envelope: DspBuffer::filled(limits.max_frames as usize, [0.0; 2], memory)?,
            generation: 1,
        })
    }
}
