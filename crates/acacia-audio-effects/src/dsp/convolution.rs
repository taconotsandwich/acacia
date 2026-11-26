//! Uniformly partitioned overlap-save convolution with independent channel histories.

use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

use super::{
    DspEffect, DspEffectKind, DspParam, DspSnapshotError, clamp_param, db_to_gain, defaults,
    flush_non_finite, input_samples, snapshot,
};

mod state;

pub const MAX_IR_PARTITIONS: usize = 256;

pub struct ConvolutionReverb {
    values: [f32; 2],
    gain: f32,
    channels: usize,
    partition_size: usize,
    fft_size: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    scratch: DspBuffer<Complex<f32>>,
    spectrum: DspBuffer<Complex<f32>>,
    time: DspBuffer<f32>,
    time_windows: DspBuffer<f32>,
    ir_channels: usize,
    ir_frames: usize,
    partition_count: usize,
    ir_partitions: DspBuffer<Complex<f32>>,
    input_fdl: DspBuffer<Complex<f32>>,
    head: usize,
    block_fill: usize,
    memory: AudioMemory,
    _fft_storage: acacia_audio_core::memory::MemoryReservation,
}

impl ConvolutionReverb {
    pub const MIX: usize = 0;
    pub const GAIN_DB: usize = 1;
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("mix", 0.0, 1.0, 0.5),
        DspParam::new("gain_db", -80.0, 24.0, 0.0),
    ];

    pub fn new(
        max_frames: usize,
        channels: usize,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let invalid_capacity = || AudioError::InvalidParameter {
            name: "convolution storage",
            reason: "capacity exceeds the addressable range",
        };
        let partition_size = max_frames
            .max(1)
            .checked_next_power_of_two()
            .ok_or_else(invalid_capacity)?;
        let fft_size = partition_size.checked_mul(2).ok_or_else(invalid_capacity)?;
        let bins = partition_size.checked_add(1).ok_or_else(invalid_capacity)?;
        let channels = if (1..=super::MAX_CHANNELS).contains(&channels) {
            channels
        } else {
            0
        };
        let window_samples = channels
            .checked_mul(fft_size)
            .ok_or_else(invalid_capacity)?;
        let fft_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::fft::plan_storage_bytes(fft_size, 2)? as u64,
        )?;
        let time = DspBuffer::filled(fft_size, 0.0, memory)?;
        let spectrum = DspBuffer::filled(bins, Complex::default(), memory)?;
        let time_windows = DspBuffer::filled(window_samples, 0.0, memory)?;
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(fft_size);
        let ifft = planner.plan_fft_inverse(fft_size);
        let scratch_len = fft.get_scratch_len().max(ifft.get_scratch_len());
        let mut effect = Self {
            values: defaults(Self::PARAMS),
            gain: 1.0,
            channels,
            partition_size,
            fft_size,
            fft,
            ifft,
            scratch: DspBuffer::filled(scratch_len, Complex::default(), memory)?,
            spectrum,
            time,
            time_windows,
            ir_channels: 0,
            ir_frames: 0,
            partition_count: 0,
            ir_partitions: DspBuffer::default(),
            input_fdl: DspBuffer::default(),
            head: 0,
            block_fill: 0,
            memory: memory.clone(),
            _fft_storage: fft_storage,
        };
        effect.recompute();
        Ok(effect)
    }

    pub fn set_impulse_response(
        &mut self,
        impulse_response: &[f32],
        channels: usize,
    ) -> Result<(), AudioError> {
        self.validate_impulse_response(impulse_response, channels)?;
        let ir_frames = impulse_response.len() / channels;
        let partition_count = ir_frames.div_ceil(self.partition_size);
        let bins = self.spectrum.len();
        let storage_len = |channels: usize| {
            channels
                .checked_mul(partition_count)
                .and_then(|count| count.checked_mul(bins))
                .ok_or(AudioError::InvalidParameter {
                    name: "convolution impulse storage",
                    reason: "capacity exceeds the addressable range",
                })
        };
        let mut ir_partitions =
            DspBuffer::filled(storage_len(channels)?, Complex::default(), &self.memory)?;
        let input_fdl = DspBuffer::filled(
            storage_len(self.channels)?,
            Complex::default(),
            &self.memory,
        )?;

        for ir_channel in 0..channels {
            for partition in 0..partition_count {
                self.time.fill(0.0);
                let first_frame = partition * self.partition_size;
                let frames = (ir_frames - first_frame).min(self.partition_size);
                for (frame, sample) in self.time[..frames].iter_mut().enumerate() {
                    *sample = impulse_response[(first_frame + frame) * channels + ir_channel];
                }
                self.fft
                    .process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch)
                    .expect("convolution forward buffers match the FFT plan");
                let base = (ir_channel * partition_count + partition) * bins;
                ir_partitions[base..base + bins].copy_from_slice(&self.spectrum);
            }
        }

        self.ir_channels = channels;
        self.ir_frames = ir_frames;
        self.partition_count = partition_count;
        self.ir_partitions = ir_partitions;
        self.input_fdl = input_fdl;
        self.reset();
        Ok(())
    }

    fn validate_impulse_response(
        &self,
        impulse_response: &[f32],
        channels: usize,
    ) -> Result<(), AudioError> {
        if self.channels == 0 {
            return Err(invalid_ir("convolution effects require 1..=64 channels"));
        }
        if channels != 1 && channels != self.channels {
            return Err(invalid_ir(format!(
                "expected a mono impulse or {} matching channels, got {channels}",
                self.channels
            )));
        }
        if impulse_response.is_empty() {
            return Err(invalid_ir("the impulse response is empty"));
        }
        if !impulse_response.len().is_multiple_of(channels) {
            return Err(invalid_ir(format!(
                "{} samples are not divisible by {channels} channels",
                impulse_response.len()
            )));
        }
        let ir_frames = impulse_response.len() / channels;
        let partitions = ir_frames.div_ceil(self.partition_size);
        if partitions > MAX_IR_PARTITIONS {
            return Err(invalid_ir(format!(
                "{partitions} partitions exceed the limit of {MAX_IR_PARTITIONS}"
            )));
        }
        if impulse_response.iter().any(|sample| !sample.is_finite()) {
            return Err(invalid_ir(
                "the impulse response contains a non-finite sample",
            ));
        }
        Ok(())
    }

    fn recompute(&mut self) {
        self.gain = db_to_gain(self.values[Self::GAIN_DB]);
    }

    fn process_segment(
        &mut self,
        samples: &mut [f32],
        channels: usize,
        frame_offset: usize,
        frames: usize,
    ) {
        for channel in 0..channels {
            self.copy_segment_to_window(samples, channels, frame_offset, frames, channel);
            self.transform_current_window(channel);
            self.accumulate_partitions(channel);
            self.ifft
                .process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch)
                .expect("convolution inverse buffers and real endpoints match the FFT plan");
            self.write_segment_output(samples, channels, frame_offset, frames, channel);
        }
    }

    fn copy_segment_to_window(
        &mut self,
        samples: &[f32],
        channels: usize,
        frame_offset: usize,
        frames: usize,
        channel: usize,
    ) {
        let base = channel * self.fft_size + self.partition_size + self.block_fill;
        for frame in 0..frames {
            self.time_windows[base + frame] = samples[(frame_offset + frame) * channels + channel];
        }
    }

    fn transform_current_window(&mut self, channel: usize) {
        let time_base = channel * self.fft_size;
        self.time
            .copy_from_slice(&self.time_windows[time_base..time_base + self.fft_size]);
        self.fft
            .process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch)
            .expect("convolution forward buffers match the FFT plan");
        let bins = self.spectrum.len();
        let fdl_base = (channel * self.partition_count + self.head) * bins;
        self.input_fdl[fdl_base..fdl_base + bins].copy_from_slice(&self.spectrum);
    }

    fn accumulate_partitions(&mut self, channel: usize) {
        self.spectrum.fill(Complex::default());
        let bins = self.spectrum.len();
        let ir_channel = if self.ir_channels == 1 { 0 } else { channel };
        for partition in 0..self.partition_count {
            let fdl_slot = (self.head + self.partition_count - partition) % self.partition_count;
            let fdl_base = (channel * self.partition_count + fdl_slot) * bins;
            let ir_base = (ir_channel * self.partition_count + partition) * bins;
            let input_bins = &self.input_fdl[fdl_base..fdl_base + bins];
            let ir_bins = &self.ir_partitions[ir_base..ir_base + bins];
            for ((output, input), ir) in self.spectrum.iter_mut().zip(input_bins).zip(ir_bins) {
                *output += *input * *ir;
            }
        }
        // DC and Nyquist stay real even if a non-finite value times zero yields NaN.
        self.spectrum[0].im = 0.0;
        self.spectrum[bins - 1].im = 0.0;
    }

    fn write_segment_output(
        &self,
        samples: &mut [f32],
        channels: usize,
        frame_offset: usize,
        frames: usize,
        channel: usize,
    ) {
        let mix = self.values[Self::MIX];
        let scale = self.gain / self.fft_size as f32;
        let output_base = self.partition_size + self.block_fill;
        for frame in 0..frames {
            let sample_index = (frame_offset + frame) * channels + channel;
            let dry = samples[sample_index];
            let wet = self.time[output_base + frame] * scale;
            let output = dry * (1.0 - mix) + wet * mix;
            samples[sample_index] = if output.is_finite() { output } else { 0.0 };
        }
    }

    fn advance_block(&mut self) {
        for channel in 0..self.channels {
            let base = channel * self.fft_size;
            self.time_windows
                .copy_within(base + self.partition_size..base + self.fft_size, base);
            self.time_windows[base + self.partition_size..base + self.fft_size].fill(0.0);
        }
        self.block_fill = 0;
        self.head = (self.head + 1) % self.partition_count;
    }
}

fn invalid_ir(message: impl Into<String>) -> AudioError {
    AudioError::Decode(format!(
        "invalid convolution impulse response: {}",
        message.into()
    ))
}

impl DspEffect for ConvolutionReverb {
    fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        self.restore_state(input)
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::dsp::DspSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        if self.partition_count == 0 || channels != self.channels {
            return;
        }

        let frame_count = samples.len() / channels;
        let mut frame_offset = 0;
        while frame_offset < frame_count {
            let frames = (frame_count - frame_offset).min(self.partition_size - self.block_fill);
            self.process_segment(samples, channels, frame_offset, frames);
            self.block_fill += frames;
            frame_offset += frames;
            if self.block_fill == self.partition_size {
                self.advance_block();
            }
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.time_windows.fill(0.0);
        self.input_fdl.fill(Complex::default());
        self.head = 0;
        self.block_fill = 0;
    }

    fn tail_samples(&self) -> usize {
        self.ir_frames
    }

    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }

    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        DspEffectKind::ConvolutionReverb.name()
    }

    fn kind(&self) -> DspEffectKind {
        DspEffectKind::ConvolutionReverb
    }
}

#[cfg(test)]
#[path = "../tests/dsp/convolution/mod.rs"]
mod tests;
