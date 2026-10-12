mod bank;
#[cfg(target_arch = "x86_64")]
mod x86;
pub(crate) use bank::{prepare, Scratch, HALF};
use bank::{PHASES, TAPS};
const EDGE_FRAMES: usize = 3 * HALF;

pub(super) struct Filter<'a> {
    input: &'a [f32],
    channels: usize,
    left: [f32; EDGE_FRAMES * 8],
    right: [f32; EDGE_FRAMES * 8],
    kernels: &'a [f32],
    half: usize,
    constant_phase: bool,
    cached_phase: f32,
    cached_weights: [f32; TAPS],
    avx_fma: bool,
}

impl<'a> Filter<'a> {
    pub(super) fn new(
        input: &'a [f32],
        history: &[f32],
        channels: usize,
        ratio: f64,
        scratch: &'a mut Scratch,
    ) -> Self {
        scratch.prepare_rate(ratio);
        let mut filter = Self {
            input,
            channels,
            left: [0.0; EDGE_FRAMES * 8],
            right: [0.0; EDGE_FRAMES * 8],
            kernels: &scratch.kernels,
            half: scratch.half,
            constant_phase: ratio.fract() == 0.0,
            cached_phase: f32::NAN,
            cached_weights: [0.0; TAPS],
            avx_fma: scratch.avx_fma,
        };
        let frames = input.len() / channels;
        let old = history.len() / channels;
        for frame in 0..EDGE_FRAMES {
            let position = frame as isize - HALF as isize;
            let sample = if position < 0 && old > 0 {
                let index = (old as isize + position).max(0) as usize;
                &history[index * channels..][..channels]
            } else {
                let index = (position.max(0) as usize).min(frames - 1);
                &input[index * channels..][..channels]
            };
            filter.left[frame * channels..][..channels].copy_from_slice(sample);
            let index = (frames as isize - TAPS as isize + frame as isize)
                .clamp(0, frames as isize - 1) as usize;
            filter.right[frame * channels..][..channels]
                .copy_from_slice(&input[index * channels..][..channels]);
        }
        filter
    }

    pub(super) fn frame(&mut self, position: f64) -> [f32; 8] {
        let phase = (position - position.floor()) as f32 * PHASES as f32;
        let index = (phase as usize).min(PHASES - 1);
        let mut blend = phase - index as f32;
        let count = self.half * 2;
        let start = index * TAPS + HALF - self.half;
        let mut kernels = [
            &self.kernels[start..start + count],
            &self.kernels[start + TAPS..start + TAPS + count],
        ];
        if self.constant_phase {
            if phase != self.cached_phase {
                interpolate_weights(
                    &mut self.cached_weights[..count],
                    kernels,
                    blend,
                    self.avx_fma,
                );
                self.cached_phase = phase;
            }
            kernels = [&self.cached_weights[..count]; 2];
            blend = 0.0;
        }
        let first = position.floor() as isize - self.half as isize + 1;
        let frames = self.input.len() / self.channels;
        if first < 0 && first + count as isize > frames as isize {
            return self.short_frame(first, kernels, blend);
        }
        let samples = if first < 0 {
            &self.left[(HALF as isize + first) as usize * self.channels..]
        } else if first as usize + count > frames {
            &self.right[(first as usize + TAPS - frames) * self.channels..]
        } else {
            &self.input[first as usize * self.channels..]
        };
        #[cfg(target_arch = "x86_64")]
        if self.avx_fma && self.channels <= 2 {
            // SAFETY: prepare() detected AVX/FMA. The selected input has a
            // complete window, and every kernel length is a multiple of eight.
            return unsafe { x86::dot(samples, kernels, blend, self.channels) };
        }
        match self.channels {
            1 => dot::<1>(samples, kernels, blend),
            2 => dot::<2>(samples, kernels, blend),
            3 => dot::<3>(samples, kernels, blend),
            4 => dot::<4>(samples, kernels, blend),
            5 => dot::<5>(samples, kernels, blend),
            6 => dot::<6>(samples, kernels, blend),
            7 => dot::<7>(samples, kernels, blend),
            8 => dot::<8>(samples, kernels, blend),
            _ => unreachable!(),
        }
    }

    fn short_frame(&self, first: isize, kernels: [&[f32]; 2], blend: f32) -> [f32; 8] {
        let mut result = [0.0; 8];
        let frames = self.input.len() / self.channels;
        for (tap, (&a, &b)) in kernels[0].iter().zip(kernels[1]).enumerate() {
            let weight = a + blend * (b - a);
            let frame = first + tap as isize;
            let samples = if frame < 0 {
                &self.left[(HALF as isize + frame) as usize * self.channels..]
            } else {
                &self.input[(frame as usize).min(frames - 1) * self.channels..]
            };
            for channel in 0..self.channels {
                result[channel] += weight * samples[channel];
            }
        }
        result
    }
}

fn dot<const CHANNELS: usize>(samples: &[f32], kernels: [&[f32]; 2], blend: f32) -> [f32; 8] {
    // Independent lanes permit SIMD without reassociation/fast-math flags.
    let mut sums = [[0.0_f32; CHANNELS]; 8];
    let frames = samples[..kernels[0].len() * CHANNELS]
        .as_chunks::<CHANNELS>()
        .0;
    for ((input, lower), upper) in frames
        .as_chunks::<8>()
        .0
        .iter()
        .zip(kernels[0].as_chunks::<8>().0)
        .zip(kernels[1].as_chunks::<8>().0)
    {
        for lane in 0..8 {
            let weight = lower[lane] + blend * (upper[lane] - lower[lane]);
            for channel in 0..CHANNELS {
                sums[lane][channel] += input[lane][channel] * weight;
            }
        }
    }
    let mut output = [0.0; 8];
    for channel in 0..CHANNELS {
        output[channel] = sums.iter().map(|lane| lane[channel]).sum();
    }
    output
}

#[inline(never)]
fn interpolate_weights(output: &mut [f32], kernels: [&[f32]; 2], blend: f32, avx_fma: bool) {
    #[cfg(target_arch = "x86_64")]
    if avx_fma {
        // SAFETY: preparation detected AVX/FMA. Both kernels cover output,
        // and every kernel length is a multiple of eight.
        unsafe {
            x86::interpolate(output, kernels, blend);
        }
        return;
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = avx_fma;
    for ((out, a), b) in output
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(kernels[0].as_chunks::<8>().0)
        .zip(kernels[1].as_chunks::<8>().0)
    {
        for i in 0..8 {
            out[i] = a[i] + blend * (b[i] - a[i]);
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn vectorized_filter_matches_portable_channels_and_clip_edges() {
        prepare();
        if !Scratch::default().avx_fma {
            return;
        }
        for channels in [1, 2] {
            let history: Vec<_> = (0..HALF * channels)
                .map(|index| (index as f32 * 0.137).sin())
                .collect();
            for frames in [1, 7, 63, 127, 257, 1024] {
                let input: Vec<_> = (0..frames * channels)
                    .map(|index| (index as f32 * 0.173).cos())
                    .collect();
                for ratio in [0.25, 0.91875, 1.01, 3.9, 7.9, 15.9, 16.0] {
                    let mut accelerated_scratch = Scratch::default();
                    let mut accelerated =
                        Filter::new(&input, &history, channels, ratio, &mut accelerated_scratch);
                    let mut portable_scratch = Scratch::default();
                    portable_scratch.avx_fma = false;
                    let mut portable =
                        Filter::new(&input, &history, channels, ratio, &mut portable_scratch);

                    for frame in 0..frames {
                        let position = frame as f64 + 0.37;
                        let actual = accelerated.frame(position);
                        let expected = portable.frame(position);
                        for channel in 0..channels {
                            assert!((actual[channel] - expected[channel]).abs() < 3e-6,
                                "SIMD mismatch: channels={channels} frames={frames} ratio={ratio} position={position}");
                        }
                    }
                }
            }
        }
    }
}
