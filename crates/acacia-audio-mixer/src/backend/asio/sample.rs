//! How ASIO drivers lay out samples in their channel buffers.

use cpal::SampleFormat;

/// One sample as a driver stores it. Each channel has its own buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NativeSample {
    format: SampleFormat,
    big_endian: bool,
}

impl NativeSample {
    /// The layout behind an `ASIOSampleType` code. The codes left out are DSD
    /// and the kinds that align fewer bits inside a 32-bit word.
    pub(super) fn from_code(code: i32) -> Option<Self> {
        let (kind, big_endian) = match code {
            0..=4 => (code, true),
            16..=20 => (code - 16, false),
            _ => return None,
        };
        let format = match kind {
            0 => SampleFormat::I16,
            1 => SampleFormat::I24,
            2 => SampleFormat::I32,
            3 => SampleFormat::F32,
            _ => SampleFormat::F64,
        };
        Some(Self { format, big_endian })
    }

    /// The format stream callbacks see.
    pub(super) const fn format(self) -> SampleFormat {
        self.format
    }

    /// Bytes one sample takes in a driver buffer.
    pub(super) const fn bytes(self) -> usize {
        match self.format {
            SampleFormat::I16 => 2,
            SampleFormat::I24 => 3,
            SampleFormat::F64 => 8,
            _ => 4,
        }
    }

    /// Copies a driver's channel buffer into `channel` of interleaved samples.
    pub(super) fn read_channel(self, native: &[u8], samples: &mut [u8], channel: usize, channels: usize) {
        let big = self.big_endian;
        match self.format {
            SampleFormat::I16 => read::<2, 2>(native, samples, channel, channels, |sample| host_order(sample, big)),
            SampleFormat::I24 => read::<3, 4>(native, samples, channel, channels, |sample| {
                i24_from(sample, big).to_ne_bytes()
            }),
            SampleFormat::F64 => read::<8, 8>(native, samples, channel, channels, |sample| host_order(sample, big)),
            _ => read::<4, 4>(native, samples, channel, channels, |sample| host_order(sample, big)),
        }
    }

    /// Adds `channel` of interleaved samples to a driver's channel buffer.
    /// Integers saturate.
    pub(super) fn mix_channel(self, samples: &[u8], native: &mut [u8], channel: usize, channels: usize) {
        let big = self.big_endian;
        match self.format {
            SampleFormat::I16 => mix::<2, 2>(samples, native, channel, channels, |sample, mixed| {
                let mixed = i16::from_ne_bytes(host_order(mixed, big));
                host_order(mixed.saturating_add(i16::from_ne_bytes(sample)).to_ne_bytes(), big)
            }),
            SampleFormat::I24 => mix::<4, 3>(samples, native, channel, channels, |sample, mixed| {
                let sum = i24_from(mixed, big).saturating_add(i32::from_ne_bytes(sample));
                i24_to(sum.clamp(-0x80_0000, 0x7f_ffff), big)
            }),
            SampleFormat::I32 => mix::<4, 4>(samples, native, channel, channels, |sample, mixed| {
                let mixed = i32::from_ne_bytes(host_order(mixed, big));
                host_order(mixed.saturating_add(i32::from_ne_bytes(sample)).to_ne_bytes(), big)
            }),
            SampleFormat::F64 => mix::<8, 8>(samples, native, channel, channels, |sample, mixed| {
                let mixed = f64::from_ne_bytes(host_order(mixed, big));
                host_order((mixed + f64::from_ne_bytes(sample)).to_ne_bytes(), big)
            }),
            _ => mix::<4, 4>(samples, native, channel, channels, |sample, mixed| {
                let mixed = f32::from_ne_bytes(host_order(mixed, big));
                host_order((mixed + f32::from_ne_bytes(sample)).to_ne_bytes(), big)
            }),
        }
    }
}

fn read<const NATIVE: usize, const HOST: usize>(
    native: &[u8],
    samples: &mut [u8],
    channel: usize,
    channels: usize,
    convert: impl Fn([u8; NATIVE]) -> [u8; HOST],
) {
    let samples = samples.as_chunks_mut::<HOST>().0.iter_mut();
    for (sample, native) in samples
        .skip(channel)
        .step_by(channels)
        .zip(native.as_chunks::<NATIVE>().0)
    {
        *sample = convert(*native);
    }
}

fn mix<const HOST: usize, const NATIVE: usize>(
    samples: &[u8],
    native: &mut [u8],
    channel: usize,
    channels: usize,
    add: impl Fn([u8; HOST], [u8; NATIVE]) -> [u8; NATIVE],
) {
    let samples = samples.as_chunks::<HOST>().0.iter();
    for (sample, native) in samples
        .skip(channel)
        .step_by(channels)
        .zip(native.as_chunks_mut::<NATIVE>().0)
    {
        *native = add(*sample, *native);
    }
}

/// Moves bytes between a driver's order and this machine's, either way.
fn host_order<const N: usize>(mut bytes: [u8; N], big_endian: bool) -> [u8; N] {
    if big_endian != cfg!(target_endian = "big") {
        bytes.reverse();
    }
    bytes
}

fn i24_from([first, middle, last]: [u8; 3], big_endian: bool) -> i32 {
    let (low, high) = if big_endian { (last, first) } else { (first, last) };
    i32::from_le_bytes([0, low, middle, high]) >> 8
}

fn i24_to(value: i32, big_endian: bool) -> [u8; 3] {
    let [low, middle, high, _] = value.to_le_bytes();
    if big_endian {
        [high, middle, low]
    } else {
        [low, middle, high]
    }
}

#[cfg(test)]
#[path = "../../tests/backend/asio/sample.rs"]
mod tests;
