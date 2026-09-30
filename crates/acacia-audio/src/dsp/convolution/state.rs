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

fn complex_bins_valid(bins: &[[f32; 2]], width: usize) -> bool {
    bins.chunks_exact(width).all(|partition| {
        partition[0][1] == 0.0
            && partition[width - 1][1] == 0.0
            && partition.iter().flatten().all(|value| value.is_finite())
    })
}

fn restore_bins(bins: Vec<[f32; 2]>) -> Box<[Complex<f32>]> {
    bins.into_iter()
        .map(|[re, im]| Complex::new(re, im))
        .collect()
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
        let saved: ConvolutionState<Vec<f32>, Vec<[f32; 2]>> = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || !saved.gain.is_finite()
            || saved.gain < 0.0
            || saved.channels != self.channels
            || saved.partition_size != self.partition_size
            || saved.fft_size != self.fft_size
            || saved.time_windows.len() != self.time_windows.len()
            || saved.ir_channels != self.ir_channels
            || saved.ir_frames != self.ir_frames
            || saved.partition_count != self.partition_count
            || saved.ir_partitions.len() != self.ir_partitions.len()
            || saved.input_fdl.len() != self.input_fdl.len()
            || saved.block_fill >= saved.partition_size
            || if saved.partition_count == 0 {
                saved.head != 0 || saved.block_fill != 0
            } else {
                saved.head >= saved.partition_count
            }
            || !saved.time_windows.iter().all(|value| value.is_finite())
            || !complex_bins_valid(&saved.ir_partitions, self.spectrum.len())
            || !complex_bins_valid(&saved.input_fdl, self.spectrum.len())
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let ir_partitions = restore_bins(saved.ir_partitions);
        let input_fdl = restore_bins(saved.input_fdl);
        self.values = saved.values;
        self.gain = saved.gain;
        self.time_windows = saved.time_windows.into_boxed_slice();
        self.ir_partitions = ir_partitions;
        self.input_fdl = input_fdl;
        self.head = saved.head;
        self.block_fill = saved.block_fill;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/dsp/snapshots/convolution_state.rs"]
mod tests;
