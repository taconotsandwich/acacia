use super::*;
use serde::{Serialize, Serializer, ser::SerializeSeq};

#[derive(serde::Serialize, serde::Deserialize)]
struct ConvolutionState<B, C> {
    values: [f32; 2],
    gain: f32,
    channels: usize,
    partition_size: usize,
    fft_size: usize,
    time_windows: B,
    ir_channels: usize,
    ir_frames: usize,
    partition_count: usize,
    ir_partitions: C,
    input_fdl: C,
    head: usize,
    block_fill: usize,
}

struct ComplexSamples<'a>(&'a [Complex<f32>]);

impl Serialize for ComplexSamples<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&[value.re, value.im])?;
        }
        sequence.end()
    }
}

impl ConvolutionReverb {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        // The FFT plans and work buffers contain no history: every transform
        // overwrites them before use. The partial time windows and FDL do.
        ConvolutionState {
            values: self.values,
            gain: self.gain,
            channels: self.channels,
            partition_size: self.partition_size,
            fft_size: self.fft_size,
            time_windows: self.time_windows.as_ref(),
            ir_channels: self.ir_channels,
            ir_frames: self.ir_frames,
            partition_count: self.partition_count,
            ir_partitions: ComplexSamples(&self.ir_partitions),
            input_fdl: ComplexSamples(&self.input_fdl),
            head: self.head,
            block_fill: self.block_fill,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let bins = self.spectrum.len();
        let valid_bin = |index: usize, [re, im]: [f32; 2]| {
            let bin = index % bins;
            re.is_finite() && im.is_finite() && ((bin != 0 && bin != bins - 1) || im == 0.0)
        };
        let saved = ConvolutionState {
            values: reader.read()?,
            gain: reader.read()?,
            channels: reader.read()?,
            partition_size: reader.read()?,
            fft_size: reader.read()?,
            time_windows: reader.samples(self.time_windows.len())?,
            ir_channels: reader.read()?,
            ir_frames: reader.read()?,
            partition_count: reader.read()?,
            ir_partitions: reader.sequence(self.ir_partitions.len(), valid_bin)?,
            input_fdl: reader.sequence(self.input_fdl.len(), valid_bin)?,
            head: reader.read()?,
            block_fill: reader.read()?,
        };
        reader.finish()?;
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || !saved.gain.is_finite()
            || saved.gain < 0.0
            || saved.channels != self.channels
            || saved.partition_size != self.partition_size
            || saved.fft_size != self.fft_size
            || saved.ir_channels != self.ir_channels
            || saved.ir_frames != self.ir_frames
            || saved.partition_count != self.partition_count
            || saved.block_fill >= saved.partition_size
            || if saved.partition_count == 0 {
                saved.head != 0 || saved.block_fill != 0
            } else {
                saved.head >= saved.partition_count
            }
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = saved.values;
        self.gain = saved.gain;
        saved.time_windows.copy_to(&mut self.time_windows);
        for (target, [re, im]) in self
            .ir_partitions
            .iter_mut()
            .zip(saved.ir_partitions.iter())
        {
            *target = Complex::new(re, im);
        }
        for (target, [re, im]) in self.input_fdl.iter_mut().zip(saved.input_fdl.iter()) {
            *target = Complex::new(re, im);
        }
        self.head = saved.head;
        self.block_fill = saved.block_fill;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/dsp/snapshots/convolution_state.rs"]
mod tests;
