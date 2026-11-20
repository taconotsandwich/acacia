use crate::dsp::snapshot::{Reader, Sequence};
use crate::dsp::{DspSnapshotError, MAX_CHANNELS, frames_for_ms};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

pub(super) const MAX_MS: f32 = 10.0;

pub(super) struct Lookahead {
    lines: DspBuffer<f32>,
    peaks: DspBuffer<f32>,
    top_lines: DspBuffer<f32>,
    top_peaks: DspBuffer<f32>,
    channels: usize,
    capacity: usize,
    write: usize,
    frames: usize,
    key_delay: usize,
    max_key_delay: usize,
}

#[derive(serde::Serialize)]
pub(super) struct State<B> {
    channels: usize,
    capacity: usize,
    lines: B,
    peaks: B,
    write: usize,
    frames: usize,
    key_delay: usize,
    max_key_delay: usize,
}

impl Lookahead {
    pub(super) fn new(
        max_key_delay: usize,
        channels: usize,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        let invalid = || AudioError::InvalidParameter {
            name: "multiband lookahead",
            reason: "capacity exceeds the addressable range",
        };
        let capacity = frames_for_ms(MAX_MS, rate)
            .checked_add(max_key_delay)
            .and_then(|frames| frames.checked_add(1))
            .ok_or_else(invalid)?;
        let samples = capacity
            .checked_mul(channels)
            .and_then(|n| n.checked_mul(3))
            .ok_or_else(invalid)?;
        Ok(Self {
            lines: DspBuffer::filled(samples, 0.0, memory)?,
            peaks: DspBuffer::filled(capacity * 3, 0.0, memory)?,
            top_lines: DspBuffer::filled(capacity * channels, 0.0, memory)?,
            top_peaks: DspBuffer::filled(capacity, 0.0, memory)?,
            channels,
            capacity,
            write: 0,
            frames: 0,
            key_delay: 0,
            max_key_delay,
        })
    }

    pub(super) fn channels(&self) -> usize {
        self.channels
    }
    pub(super) fn capacity(&self) -> usize {
        self.capacity
    }
    pub(super) fn frames(&self) -> usize {
        self.frames + self.key_delay
    }
    pub(super) fn delay_frames(&self, milliseconds: f32, rate: u32) -> usize {
        frames_for_ms(milliseconds, rate).min(self.capacity - self.max_key_delay - 1)
    }
    pub(super) fn set_delay(&mut self, milliseconds: f32, rate: u32) {
        self.frames = self.delay_frames(milliseconds, rate);
    }

    pub(super) fn set_key_delay(&mut self, enabled: bool) {
        self.key_delay = if enabled { self.max_key_delay } else { 0 };
        self.peaks.fill(0.0);
        self.top_peaks.fill(0.0);
    }

    pub(super) fn key_delay(&self) -> usize {
        self.key_delay
    }

    pub(super) fn record(
        &mut self,
        bands: [&[f32]; 3],
        current: [f32; 3],
        detector_delay: usize,
    ) -> [f32; 3] {
        for (band, samples) in bands.iter().enumerate() {
            for (channel, sample) in samples.iter().copied().enumerate() {
                self.lines[(self.write * self.channels + channel) * 3 + band] = sample;
            }
        }
        self.peaks[self.write * 3..self.write * 3 + 3].copy_from_slice(&current);
        // Keep transients in the detector until their delayed program frame
        // leaves the window, even when the configured release is immediate.
        let mut peaks = [0.0f32; 3];
        for offset in detector_delay..=detector_delay + self.frames {
            let slot = (self.write + self.capacity - offset) % self.capacity;
            for (band, peak) in peaks.iter_mut().enumerate() {
                *peak = peak.max(self.peaks[slot * 3 + band]);
            }
        }
        peaks
    }

    pub(super) fn mix(&mut self, gains: [f32; 3], output: &mut [f32]) {
        let read = (self.write + self.capacity - self.frames - self.key_delay) % self.capacity;
        for (channel, sample) in output.iter_mut().enumerate() {
            let read = (read * self.channels + channel) * 3;
            *sample = self.lines[read] * gains[0]
                + self.lines[read + 1] * gains[1]
                + self.lines[read + 2] * gains[2];
        }
    }

    pub(super) fn record_top(
        &mut self,
        samples: &[f32],
        current: f32,
        detector_delay: usize,
    ) -> f32 {
        for (channel, sample) in samples.iter().copied().enumerate() {
            self.top_lines[self.write * self.channels + channel] = sample;
        }
        self.top_peaks[self.write] = current;
        let mut peak = 0.0f32;
        for offset in detector_delay..=detector_delay + self.frames {
            let slot = (self.write + self.capacity - offset) % self.capacity;
            peak = peak.max(self.top_peaks[slot]);
        }
        peak
    }

    pub(super) fn add_top(&self, gain: f32, output: &mut [f32]) {
        let read = (self.write + self.capacity - self.frames - self.key_delay) % self.capacity;
        for (channel, sample) in output.iter_mut().enumerate() {
            *sample += self.top_lines[read * self.channels + channel] * gain;
        }
    }

    pub(super) fn advance(&mut self) {
        self.write = (self.write + 1) % self.capacity;
    }

    pub(super) fn reset(&mut self) {
        self.lines.fill(0.0);
        self.peaks.fill(0.0);
        self.reset_top();
        self.write = 0;
    }

    pub(super) fn reset_top(&mut self) {
        self.top_lines.fill(0.0);
        self.top_peaks.fill(0.0);
    }

    pub(super) fn top_state(&self) -> (&[f32], &[f32]) {
        (&self.top_lines, &self.top_peaks)
    }

    pub(super) fn top_sizes(&self) -> (usize, usize) {
        (self.top_lines.len(), self.top_peaks.len())
    }

    pub(super) fn restore_top(&mut self, lines: Sequence<'_, f32>, peaks: Sequence<'_, f32>) {
        lines.copy_to(&mut self.top_lines);
        peaks.copy_to(&mut self.top_peaks);
    }

    pub(super) fn state(&self) -> State<&[f32]> {
        State {
            channels: self.channels,
            capacity: self.capacity,
            lines: &self.lines,
            peaks: &self.peaks,
            write: self.write,
            frames: self.frames,
            key_delay: self.key_delay,
            max_key_delay: self.max_key_delay,
        }
    }

    pub(super) fn read_state<'a>(
        &self,
        reader: &mut Reader<'a>,
        milliseconds: f32,
        rate: u32,
        external: bool,
    ) -> Result<State<Sequence<'a, f32>>, DspSnapshotError> {
        let state = State {
            channels: reader.read()?,
            capacity: reader.read()?,
            lines: reader.samples(self.lines.len())?,
            peaks: reader.sequence(self.peaks.len(), |_, value: f32| {
                value.is_finite() && value >= 0.0
            })?,
            write: reader.read()?,
            frames: reader.read()?,
            key_delay: reader.read()?,
            max_key_delay: reader.read()?,
        };
        if state.channels != self.channels
            || state.capacity != self.capacity
            || state.max_key_delay != self.max_key_delay
            || state.key_delay != if external { self.max_key_delay } else { 0 }
            || state.write >= self.capacity
            || state.frames != self.delay_frames(milliseconds, rate)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        Ok(state)
    }

    pub(super) fn restore(&mut self, state: State<Sequence<'_, f32>>) {
        state.lines.copy_to(&mut self.lines);
        state.peaks.copy_to(&mut self.peaks);
        self.write = state.write;
        self.frames = state.frames;
        self.key_delay = state.key_delay;
    }
}
