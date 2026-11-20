use acacia_audio_core::memory::AudioMemoryInternal;
use std::collections::VecDeque;

use self::vocoder::Vocoder;

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::resample::{
    MAX_FILTER_LOOKAHEAD, ResampleScratch, ResampleSpec, convert_source_format_into,
    snap_source_frame,
};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(crate) const WINDOW: usize = 2048;
pub(crate) const HOP: usize = WINDOW / 32;
pub(crate) const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 4.0;
const MAX_STRETCH: f64 = MAX_RATE / MIN_RATE;

mod state;
mod storage;
mod vocoder;
pub use state::{Snapshot, TimePitchState};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Segment {
    position: f64,
    frames: usize,
    pitch: f64,
    source: SourcePosition,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourcePosition {
    /// Fractional input-frame position, before source loop wrapping or
    /// conversion back to the clip's original sample rate.
    pub frame: f64,
    pub step: f64,
}

/// A prepared streaming phase vocoder followed by band-limited resampling.
/// Input advances in analysis hops; output duration and musical pitch are
/// independent. All storage, FFT plans and filter tables are prepared here,
/// before ownership moves to the render thread.
pub struct TimePitchProcessor {
    channels: usize,
    sample_rate: u32,
    window: usize,
    hop: usize,
    vocoders: Vec<Vocoder>,
    windows: Vec<Vec<f32>>,
    chunks: Vec<Vec<f32>>,
    filled: usize,
    input_frames: u64,
    stretched: Vec<f32>,
    synthesis_end: f64,
    output_fraction: f64,
    segments: VecDeque<Segment>,
    resample: ResampleScratch,
    converted: Vec<f32>,
    output: VecDeque<f32>,
    positions: VecDeque<SourcePosition>,
    _storage: MemoryReservation,
}

impl TimePitchProcessor {
    pub fn new(
        channels: usize,
        sample_rate: u32,
        window: usize,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        assert!((1..=crate::dsp::MAX_CHANNELS).contains(&channels));
        assert!(matches!(window, 512 | 2048 | 4096));
        let hop = window / 32;
        let sample_rate = sample_rate.max(1);
        let chunk_capacity = hop * MAX_STRETCH as usize + 1;
        let stretched_capacity = (window * 2 + MAX_FILTER_LOOKAHEAD * 2) * channels;
        let converted_capacity = (hop * MAX_RATE as usize + 1) * channels;
        let output_frames = window * MAX_RATE as usize + hop * 8;
        let segment_capacity = window / hop + MAX_FILTER_LOOKAHEAD + 1;
        let bytes = channels * (size_of::<Vocoder>() + 2 * size_of::<Vec<f32>>())
            + (window * channels
                + chunk_capacity * channels
                + stretched_capacity
                + converted_capacity
                + output_frames * channels)
                * size_of::<f32>()
            + output_frames * size_of::<SourcePosition>()
            + segment_capacity * size_of::<Segment>()
            + ResampleScratch::storage_bytes()
            + channels * storage::vocoder_bytes(window)?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let resample = ResampleScratch::new(memory)?;
        let vocoders = (0..channels).map(|_| Vocoder::new(window, hop)).collect();
        let mut result = Self {
            channels,
            sample_rate,
            window,
            hop,
            vocoders,
            windows: (0..channels).map(|_| vec![0.0; window]).collect(),
            chunks: (0..channels)
                .map(|_| Vec::with_capacity(chunk_capacity))
                .collect(),
            filled: 0,
            input_frames: 0,
            stretched: Vec::with_capacity(stretched_capacity),
            synthesis_end: MAX_FILTER_LOOKAHEAD as f64,
            output_fraction: 0.0,
            segments: VecDeque::from(Vec::with_capacity(segment_capacity)),
            resample,
            converted: Vec::with_capacity(converted_capacity),
            output: VecDeque::from(Vec::with_capacity(output_frames * channels)),
            positions: VecDeque::from(Vec::with_capacity(output_frames)),
            _storage: storage,
        };
        result.reset();
        Ok(result)
    }

    /// Upper bound for priming a one-input/one-output pitch effect, including
    /// the sinc lookahead at the minimum supported transposition ratio.
    pub(crate) const fn pitch_latency() -> usize {
        WINDOW + MAX_FILTER_LOOKAHEAD * 4 + HOP
    }

    /// Return false without consuming input when the caller must drain output.
    pub fn push(&mut self, frame: &[f32], tempo: f64, pitch: f64) -> bool {
        assert_eq!(frame.len(), self.channels);
        let maximum_batch = (MAX_FILTER_LOOKAHEAD + self.hop) * 4 + 2;
        if self.output.capacity() - self.output.len() < maximum_batch * self.channels
            || self.positions.capacity() - self.positions.len() < maximum_batch
        {
            return false;
        }
        for (channel, window) in self.windows.iter_mut().enumerate() {
            // Mid/side analysis keeps a centered stereo signal phase coherent.
            let sample = if self.channels == 2 {
                if channel == 0 {
                    (frame[0] + frame[1]) * 0.5
                } else {
                    (frame[0] - frame[1]) * 0.5
                }
            } else {
                frame[channel]
            };
            window[self.filled] = if sample.is_finite() { sample } else { 0.0 };
        }
        self.filled += 1;
        self.input_frames += 1;
        if self.filled == self.window {
            let tempo = if tempo.is_finite() {
                tempo.clamp(MIN_RATE, MAX_RATE)
            } else {
                1.0
            };
            let pitch = if pitch.is_finite() {
                pitch.clamp(MIN_RATE, MAX_RATE)
            } else {
                1.0
            };
            self.synthesize(tempo, pitch);
            for window in &mut self.windows {
                window.copy_within(self.hop.., 0);
            }
            self.filled -= self.hop;
        }
        true
    }

    pub fn pop(&mut self, frame: &mut [f32]) -> Option<SourcePosition> {
        assert_eq!(frame.len(), self.channels);
        // Keep the next position available: a tempo change within the next
        // output interval can make its exact source advance differ from the
        // tempo at the interval's beginning.
        if self.positions.len() < 2 {
            return None;
        }
        for sample in frame {
            *sample = self.output.pop_front().expect("complete output frame");
        }
        let mut position = self
            .positions
            .pop_front()
            .expect("output frame source position");
        position.step =
            self.positions.front().expect("next output position").frame - position.frame;
        Some(position)
    }

    pub fn reset(&mut self) {
        for vocoder in &mut self.vocoders {
            vocoder.reset();
        }
        for window in &mut self.windows {
            window.fill(0.0);
        }
        self.filled = 0;
        self.input_frames = 0;
        self.stretched.clear();
        self.stretched
            .resize(MAX_FILTER_LOOKAHEAD * self.channels, 0.0);
        self.synthesis_end = MAX_FILTER_LOOKAHEAD as f64;
        self.output_fraction = 0.0;
        self.segments.clear();
        self.output.clear();
        self.positions.clear();
    }

    fn synthesize(&mut self, tempo: f64, pitch: f64) {
        let ratio = pitch / tempo;
        for (vocoder, window) in self.vocoders.iter_mut().zip(&self.windows) {
            vocoder.analyze(window);
        }
        if let [mid, side] = self.vocoders.as_mut_slice() {
            Vocoder::link_channels(mid, side);
        }
        for (vocoder, chunk) in self.vocoders.iter_mut().zip(&mut self.chunks) {
            vocoder.render(ratio, chunk);
        }
        let frames = self.chunks[0].len();
        assert!(self.stretched.len() + frames * self.channels <= self.stretched.capacity());
        for frame in 0..frames {
            for chunk in &self.chunks {
                self.stretched.push(chunk[frame]);
            }
        }

        // Place output samples on one continuous clock. Rounding each hop's
        // duration separately would change tempo and drift at fractional rates.
        let duration = self.hop as f64 / tempo;
        let end = snap_source_frame(self.output_fraction + duration);
        let first_offset = self.output_fraction.ceil() - self.output_fraction;
        let output_frames = (end.ceil() - self.output_fraction.ceil()) as usize;
        assert!(self.segments.len() < self.segments.capacity());
        self.segments.push_back(Segment {
            position: self.synthesis_end + first_offset * pitch,
            frames: output_frames,
            pitch,
            source: SourcePosition {
                frame: (self.input_frames - self.window as u64) as f64 + first_offset * tempo,
                step: tempo,
            },
        });
        self.output_fraction = end.fract();
        self.synthesis_end += self.hop as f64 * ratio;
        self.render_ready();
    }

    fn render_ready(&mut self) {
        let ready_end =
            (self.stretched.len() / self.channels).saturating_sub(MAX_FILTER_LOOKAHEAD) as f64;
        while let Some(segment) = self.segments.front_mut() {
            let available =
                snap_source_frame((ready_end - segment.position).max(0.0) / segment.pitch).ceil()
                    as usize;
            let frames = segment.frames.min(available);
            if frames == 0 {
                break;
            }
            segment.position = convert_source_format_into(
                &self.stretched,
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: &[],
                    input_channels: self.channels,
                    source_rate: (segment.pitch * f64::from(self.sample_rate)).into(),
                    output_rate: self.sample_rate,
                    source_phase: segment.position,
                    output_channels: self.channels,
                    max_output_frames: frames,
                },
                &mut self.converted,
                &mut self.resample,
            );
            assert_eq!(self.converted.len(), frames * self.channels);
            assert!(self.output.len() + self.converted.len() <= self.output.capacity());
            if self.channels == 2 {
                for pair in self.converted.as_chunks_mut::<2>().0 {
                    let (mid, side) = (pair[0], pair[1]);
                    pair[0] = mid + side;
                    pair[1] = mid - side;
                }
            }
            self.output.extend(
                self.converted
                    .iter()
                    .map(|&sample| if sample.is_finite() { sample } else { 0.0 }),
            );
            for frame in 0..frames {
                self.positions.push_back(SourcePosition {
                    frame: segment.source.frame + frame as f64 * segment.source.step,
                    step: segment.source.step,
                });
            }
            segment.source.frame += frames as f64 * segment.source.step;
            segment.frames -= frames;
            if segment.frames == 0 {
                self.segments.pop_front();
            } else {
                break;
            }
        }
        let next = self
            .segments
            .front()
            .map_or(self.synthesis_end, |segment| segment.position);
        let discarded = (next.floor() as usize).saturating_sub(MAX_FILTER_LOOKAHEAD);
        if discarded != 0 {
            let samples = discarded * self.channels;
            self.stretched.copy_within(samples.., 0);
            self.stretched.truncate(self.stretched.len() - samples);
            self.synthesis_end -= discarded as f64;
            for segment in &mut self.segments {
                segment.position -= discarded as f64;
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/time_pitch.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/time_pitch_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "tests/time_pitch_quality.rs"]
mod quality_tests;
