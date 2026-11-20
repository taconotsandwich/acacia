mod bank;
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod neon;
#[cfg(target_arch = "x86_64")]
mod x86;
pub(crate) use bank::{BankCache, HALF};
use bank::{PHASES, TAPS};
pub use bank::{PreparedBank, Scratch};

#[derive(Debug, Clone, Copy)]
pub struct BufferedLoop {
    pub start: usize,
    pub end: usize,
    pub wrapped: bool,
}

pub(super) struct Filter<'a> {
    input: &'a [f32],
    history: &'a [f32],
    channels: usize,
    scratch: &'a mut Scratch,
    half: usize,
    constant_phase: bool,
    simd: bool,
    ratio: f64,
    loop_region: Option<BufferedLoop>,
}

impl<'a> Filter<'a> {
    pub(super) fn new(
        input: &'a [f32],
        history: &'a [f32],
        channels: usize,
        ratio: f64,
        scratch: &'a mut Scratch,
    ) -> Self {
        scratch.prepare_rate(ratio);
        let half = scratch.half;
        let simd = scratch.simd;
        Self {
            input,
            history,
            channels,
            scratch,
            half,
            constant_phase: ratio.fract() == 0.0,
            simd,
            ratio,
            loop_region: None,
        }
    }

    pub(super) fn with_loop(mut self, loop_region: Option<BufferedLoop>) -> Self {
        self.loop_region = loop_region;
        self
    }

    pub(super) fn set_rate(&mut self, ratio: f64) {
        if self.ratio == ratio {
            return;
        }
        self.ratio = ratio;
        self.scratch.prepare_rate(ratio);
        self.half = self.scratch.half;
        self.constant_phase = ratio.fract() == 0.0;
        self.scratch.cached_phase = f32::NAN;
    }

    pub(super) fn frame(&mut self, position: f64) -> [f32; 8] {
        self.window(position).narrow()
    }

    pub(super) fn frame_into(&mut self, position: f64, output: &mut [f32]) {
        debug_assert_eq!(output.len(), self.channels);
        self.window(position).wide(output);
    }

    fn window(&mut self, position: f64) -> Window<'_> {
        let phase = (position - position.floor()) as f32 * PHASES as f32;
        let index = (phase as usize).min(PHASES - 1);
        self.scratch.prepare_phase(index);
        self.scratch.prepare_phase(index + 1);
        let mut blend = phase - index as f32;
        let count = self.half * 2;
        let start = index * TAPS + HALF - self.half;
        let mut kernels = [
            &self.scratch.kernels[start..start + count],
            &self.scratch.kernels[start + TAPS..start + TAPS + count],
        ];
        if self.constant_phase {
            if phase != self.scratch.cached_phase {
                interpolate_weights(
                    &mut self.scratch.cached_weights[..count],
                    kernels,
                    blend,
                    self.simd,
                );
                self.scratch.cached_phase = phase;
            }
            kernels = [&self.scratch.cached_weights[..count]; 2];
            blend = 0.0;
        }
        Window {
            input: self.input,
            history: self.history,
            channels: self.channels,
            first: position.floor() as isize - self.half as isize + 1,
            kernels,
            blend,
            loop_region: self.loop_region,
            #[cfg(any(
                target_arch = "x86_64",
                all(target_arch = "aarch64", target_feature = "neon")
            ))]
            simd: self.simd,
        }
    }
}

struct Window<'a> {
    input: &'a [f32],
    history: &'a [f32],
    channels: usize,
    first: isize,
    kernels: [&'a [f32]; 2],
    blend: f32,
    loop_region: Option<BufferedLoop>,
    #[cfg(any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", target_feature = "neon")
    ))]
    simd: bool,
}

impl Window<'_> {
    fn narrow(&self) -> [f32; 8] {
        let first = self.first;
        let kernels = self.kernels;
        let blend = self.blend;
        let count = kernels[0].len();
        let frames = self.input.len() / self.channels;
        if first < 0
            || first + count as isize > frames as isize
            || self.loop_region.is_some_and(|region| {
                first + count as isize > region.end as isize
                    || (region.wrapped && first < region.start as isize)
            })
        {
            return self.short_frame(first, kernels, blend);
        }
        let samples = &self.input[first as usize * self.channels..];
        #[cfg(target_arch = "x86_64")]
        if self.simd && self.channels <= 2 {
            // SAFETY: prepare() detected AVX/FMA. The selected input has a
            // complete window, and every kernel length is a multiple of eight.
            return unsafe { x86::dot(samples, kernels, blend, self.channels) };
        }
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        if self.simd && self.channels <= 2 {
            // SAFETY: NEON is enabled for this target. The input covers the
            // complete window and both kernels contain a multiple of eight taps.
            return unsafe { neon::dot(samples, kernels, blend, self.channels) };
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

    fn wide(&self, output: &mut [f32]) {
        let mut sums = [[0.0; crate::MAX_AUDIO_CHANNELS]; 8];
        for (tap, (&lower, &upper)) in self.kernels[0].iter().zip(self.kernels[1]).enumerate() {
            let position = self.first + tap as isize;
            let source = self.source(position);
            let weight = lower + self.blend * (upper - lower);
            for (sum, sample) in sums[tap % 8].iter_mut().zip(source) {
                *sum += sample * weight;
            }
        }
        for (channel, destination) in output.iter_mut().enumerate() {
            *destination = sums.iter().map(|lane| lane[channel]).sum();
        }
    }

    fn source(&self, position: isize) -> &[f32] {
        &self.source_span(position)[..self.channels]
    }

    fn source_span(&self, mut position: isize) -> &[f32] {
        let frames = self.input.len() / self.channels;
        let mut end = frames;
        if let Some(region) = self.loop_region {
            if position >= region.end as isize
                || (region.wrapped && position < region.start as isize)
            {
                position = region.start as isize
                    + (position - region.start as isize)
                        .rem_euclid((region.end - region.start) as isize);
            }
            end = region.end;
        }
        let history_frames = self.history.len() / self.channels;
        if position < 0 && history_frames > 0 {
            let index = (history_frames as isize + position).max(0) as usize;
            let end = if position < -(history_frames as isize) {
                1
            } else {
                history_frames
            };
            &self.history[index * self.channels..end * self.channels]
        } else {
            let index = (position.max(0) as usize).min(frames - 1);
            if position < 0 || position >= frames as isize {
                end = index + 1;
            }
            &self.input[index * self.channels..end * self.channels]
        }
    }

    fn short_frame(&self, first: isize, kernels: [&[f32]; 2], blend: f32) -> [f32; 8] {
        match self.channels {
            1 => self.edge_frame::<1>(first, kernels, blend),
            2 => self.edge_frame::<2>(first, kernels, blend),
            3 => self.edge_frame::<3>(first, kernels, blend),
            4 => self.edge_frame::<4>(first, kernels, blend),
            5 => self.edge_frame::<5>(first, kernels, blend),
            6 => self.edge_frame::<6>(first, kernels, blend),
            7 => self.edge_frame::<7>(first, kernels, blend),
            8 => self.edge_frame::<8>(first, kernels, blend),
            _ => unreachable!(),
        }
    }

    fn edge_frame<const CHANNELS: usize>(
        &self,
        first: isize,
        kernels: [&[f32]; 2],
        blend: f32,
    ) -> [f32; 8] {
        // Only materialize the window being sampled. Rebuilding both padded
        // clip edges for every changing playback rate value dominates callback cost.
        let mut window = [[0.0; CHANNELS]; TAPS];
        let mut copied = 0;
        while copied < kernels[0].len() {
            let source = self.source_span(first + copied as isize);
            let frames = (kernels[0].len() - copied).min(source.len() / CHANNELS);
            window[copied..copied + frames]
                .as_flattened_mut()
                .copy_from_slice(&source[..frames * CHANNELS]);
            copied += frames;
        }
        #[cfg(target_arch = "x86_64")]
        if self.simd && CHANNELS <= 2 {
            // SAFETY: preparation detected AVX/FMA and the complete window and
            // kernels have the same lengths, each a multiple of eight frames.
            return unsafe { x86::dot(window.as_flattened(), kernels, blend, CHANNELS) };
        }
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        if self.simd && CHANNELS <= 2 {
            // SAFETY: this target enables NEON; the materialized window covers
            // both kernels, whose matching lengths are multiples of eight.
            return unsafe { neon::dot(window.as_flattened(), kernels, blend, CHANNELS) };
        }
        dot::<CHANNELS>(window.as_flattened(), kernels, blend)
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
fn interpolate_weights(output: &mut [f32], kernels: [&[f32]; 2], blend: f32, simd: bool) {
    #[cfg(target_arch = "x86_64")]
    if simd {
        // SAFETY: preparation detected AVX/FMA. Both kernels cover output,
        // and every kernel length is a multiple of eight.
        unsafe {
            x86::interpolate(output, kernels, blend);
        }
        return;
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    if simd {
        // SAFETY: NEON is enabled, the kernels cover output, and their lengths
        // are multiples of eight. The scalar fallback uses the same weights.
        unsafe { neon::interpolate(output, kernels, blend) };
        return;
    }
    #[cfg(not(any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", target_feature = "neon")
    )))]
    let _ = simd;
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

#[cfg(all(
    test,
    any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", target_feature = "neon")
    )
))]
#[path = "../tests/resample/filter/mod.rs"]
mod tests;
