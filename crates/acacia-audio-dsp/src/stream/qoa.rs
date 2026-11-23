//! Decoder for the QOA file format (qoaformat.org): a big-endian "qoaf" header
//! carrying the per-channel sample count, then frames of up to 256 slices per
//! channel. A slice packs a 4-bit scale factor and twenty 3-bit residuals that
//! drive a four-tap sign-sign LMS predictor whose state each frame restates,
//! which is what makes a frame decodable on its own and a seek a frame index.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::stream::decoder::AudioDecoder;
use crate::stream::load_clip;
use crate::stream::source::{DecoderSource, ReadLimit, StreamReader, StreamSource};
use acacia_audio_core::AudioCodec;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::error::AudioError;
use acacia_audio_core::error::decode_error;

pub const QOA_MAGIC: &[u8; 4] = b"qoaf";
pub const SLICE_LEN: usize = 20;
pub const SLICES_PER_FRAME: usize = 256;
/// Samples per channel in every frame but the last.
pub const FRAME_LEN: usize = SLICE_LEN * SLICES_PER_FRAME;
pub const LMS_LEN: usize = 4;

const FILE_HEADER_LEN: usize = 8;
const FRAME_HEADER_LEN: usize = 8;
const LMS_STATE_LEN: usize = LMS_LEN * 2 * 2;
const SLICE_BYTES: usize = 8;

/// `round(scalefactor * dqt)` for the scale factors `round((s + 1)^2.75)` and
/// `dqt = [0.75, -0.75, 2.5, -2.5, 4.5, -4.5, 7, -7]`, as the specification
/// tabulates them.
pub const DEQUANT_TAB: [[i32; 8]; 16] = [
    [1, -1, 3, -3, 5, -5, 7, -7],
    [5, -5, 18, -18, 32, -32, 49, -49],
    [16, -16, 53, -53, 95, -95, 147, -147],
    [34, -34, 113, -113, 203, -203, 315, -315],
    [63, -63, 210, -210, 378, -378, 588, -588],
    [104, -104, 345, -345, 621, -621, 966, -966],
    [158, -158, 528, -528, 950, -950, 1477, -1477],
    [228, -228, 760, -760, 1368, -1368, 2128, -2128],
    [316, -316, 1053, -1053, 1895, -1895, 2947, -2947],
    [422, -422, 1405, -1405, 2529, -2529, 3934, -3934],
    [548, -548, 1828, -1828, 3290, -3290, 5117, -5117],
    [696, -696, 2320, -2320, 4176, -4176, 6496, -6496],
    [868, -868, 2893, -2893, 5207, -5207, 8099, -8099],
    [1064, -1064, 3548, -3548, 6386, -6386, 9933, -9933],
    [1286, -1286, 4288, -4288, 7718, -7718, 12005, -12005],
    [1536, -1536, 5120, -5120, 9216, -9216, 14336, -14336],
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lms {
    pub history: [i32; LMS_LEN],
    pub weights: [i32; LMS_LEN],
}

impl Lms {
    pub fn predict(&self) -> i32 {
        // The bitstream defines the predictor as a wrapping 32-bit dot
        // product; widening here changes valid extreme LMS states.
        let prediction = self
            .weights
            .iter()
            .zip(&self.history)
            .fold(0i32, |sum, (weight, sample)| {
                sum.wrapping_add(weight.wrapping_mul(*sample))
            });
        prediction >> 13
    }

    pub fn update(&mut self, sample: i32, residual: i32) {
        let delta = residual >> 4;
        for (weight, history) in self.weights.iter_mut().zip(&self.history) {
            *weight = weight.wrapping_add(if *history < 0 { -delta } else { delta });
        }
        self.history.copy_within(1.., 0);
        self.history[LMS_LEN - 1] = sample;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameHeader {
    channels: u16,
    sample_rate: u32,
    samples: usize,
    size: usize,
}

/// Byte size of a frame holding `samples` per channel, header included.
pub fn frame_size(channels: usize, samples: usize) -> usize {
    FRAME_HEADER_LEN + channels * (LMS_STATE_LEN + SLICE_BYTES * samples.div_ceil(SLICE_LEN))
}

fn read_frame_header(
    reader: &mut StreamReader,
    offset: usize,
    length: u64,
) -> Result<FrameHeader, AudioError> {
    let mut header = [0u8; FRAME_HEADER_LEN];
    reader
        .seek(SeekFrom::Start(offset as u64))
        .and_then(|_| reader.read_exact(&mut header))
        .map_err(|error| AudioError::Decode(format!("read QOA frame header: {error}")))?;
    let channels = u16::from(header[0]);
    let sample_rate = u32::from_be_bytes([0, header[1], header[2], header[3]]);
    let samples = usize::from(u16::from_be_bytes([header[4], header[5]]));
    let size = usize::from(u16::from_be_bytes([header[6], header[7]]));
    if channels == 0 || channels > 8 || sample_rate == 0 {
        return Err(decode_error(
            "QOA frame header has no channels or sample rate",
        ));
    }
    if samples == 0 || samples > FRAME_LEN {
        return Err(decode_error("QOA frame sample count is out of range"));
    }
    if size != frame_size(usize::from(channels), samples) {
        return Err(decode_error(
            "QOA frame size does not match its sample count",
        ));
    }
    if length < (offset + size) as u64 {
        return Err(decode_error("QOA frame is truncated"));
    }
    Ok(FrameHeader {
        channels,
        sample_rate,
        samples,
        size,
    })
}

/// Validate frame offsets and format metadata without retaining the file data.
fn validate_frames(
    reader: &mut StreamReader,
    length: u64,
    first: &FrameHeader,
    total_frames: usize,
    frame_bytes: usize,
) -> Result<(), AudioError> {
    let mut remaining = total_frames;
    let mut offset = FILE_HEADER_LEN;
    while remaining > 0 {
        let header = read_frame_header(reader, offset, length)?;
        if header.channels != first.channels || header.sample_rate != first.sample_rate {
            return Err(decode_error(
                "QOA frames change channel count or sample rate",
            ));
        }
        if header.samples != remaining.min(FRAME_LEN) {
            return Err(decode_error(
                "QOA frame sample count does not match the header total",
            ));
        }
        remaining -= header.samples;
        offset += frame_bytes;
    }
    Ok(())
}

fn read_lms(state: &[u8], lms: &mut Lms) {
    for (i, history) in lms.history.iter_mut().enumerate() {
        *history = i32::from(i16::from_be_bytes([state[2 * i], state[2 * i + 1]]));
    }
    for (i, weight) in lms.weights.iter_mut().enumerate() {
        *weight = i32::from(i16::from_be_bytes([state[8 + 2 * i], state[9 + 2 * i]]));
    }
}

fn decode_slices(slices: &[u8], samples: usize, lms: &mut [Lms], pcm: &mut [f32]) {
    let channels = lms.len();
    let mut cursor = 0;
    for start in (0..samples).step_by(SLICE_LEN) {
        let len = SLICE_LEN.min(samples - start);
        for (channel, lms) in lms.iter_mut().enumerate() {
            let mut word = [0u8; SLICE_BYTES];
            word.copy_from_slice(&slices[cursor..cursor + SLICE_BYTES]);
            cursor += SLICE_BYTES;
            let mut slice = u64::from_be_bytes(word);
            let scalefactor = ((slice >> 60) & 0xF) as usize;
            slice <<= 4;
            for i in 0..len {
                let predicted = lms.predict();
                let quantized = ((slice >> 61) & 0x7) as usize;
                let dequantized = DEQUANT_TAB[scalefactor][quantized];
                let reconstructed = predicted.saturating_add(dequantized).clamp(-32768, 32767);
                pcm[(start + i) * channels + channel] = reconstructed as f32 / 32768.0;
                slice <<= 3;
                lms.update(reconstructed, dequantized);
            }
        }
    }
}

pub struct QoaDecoder {
    reader: StreamReader,
    length: u64,
    encoded: Vec<u8>,
    sample_rate: u32,
    channels: u16,
    total_frames: u64,
    frame_count: usize,
    frame_bytes: usize,
    next_frame: usize,
    lms: Vec<Lms>,
    pcm: Vec<f32>,
    pcm_start: usize,
    pcm_frames: usize,
}

impl QoaDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }

    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        Self::from_configured_source(DecoderSource::new(source, ReadLimit::default()))
    }

    pub(crate) fn from_configured_source(source: DecoderSource) -> Result<Self, AudioError> {
        let mut reader = source.open()?;
        let length = reader
            .seek(SeekFrom::End(0))
            .map_err(|error| AudioError::Decode(error.to_string()))?;
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|error| AudioError::Decode(error.to_string()))?;
        let mut bytes = [0u8; FILE_HEADER_LEN];
        reader
            .read_exact(&mut bytes)
            .map_err(|error| AudioError::Decode(error.to_string()))?;
        if &bytes[..4] != QOA_MAGIC {
            return Err(decode_error("not a QOA file"));
        }
        let total = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if total == 0 {
            return Err(decode_error(
                "QOA header has no sample count; streaming QOA is not supported",
            ));
        }
        let total_frames = total as usize;
        let first = read_frame_header(&mut reader, FILE_HEADER_LEN, length)?;
        source.validate_format(first.sample_rate, first.channels)?;
        let channels = usize::from(first.channels);
        let frame_bytes = frame_size(channels, FRAME_LEN);
        validate_frames(&mut reader, length, &first, total_frames, frame_bytes)?;
        Ok(Self {
            reader,
            length,
            encoded: vec![0; frame_bytes],
            sample_rate: first.sample_rate,
            channels: first.channels,
            total_frames: u64::from(total),
            frame_count: total_frames.div_ceil(FRAME_LEN),
            frame_bytes,
            next_frame: 0,
            lms: vec![Lms::default(); channels],
            pcm: vec![0.0; FRAME_LEN * channels],
            pcm_start: 0,
            pcm_frames: 0,
        })
    }

    /// Decode file frame `index` into `pcm`; false past the last frame.
    fn decode_frame(&mut self, index: usize) -> Result<bool, AudioError> {
        if index >= self.frame_count {
            return Ok(false);
        }
        let offset = FILE_HEADER_LEN + index * self.frame_bytes;
        let header = read_frame_header(&mut self.reader, offset, self.length)?;
        if header.channels != self.channels || header.sample_rate != self.sample_rate {
            return Err(decode_error("QOA frame changes format"));
        }
        self.reader
            .read_exact(&mut self.encoded[FRAME_HEADER_LEN..header.size])?;
        let bytes = &self.encoded;
        let mut cursor = FRAME_HEADER_LEN;
        for lms in &mut self.lms {
            read_lms(&bytes[cursor..cursor + LMS_STATE_LEN], lms);
            cursor += LMS_STATE_LEN;
        }
        decode_slices(
            &bytes[cursor..header.size],
            header.samples,
            &mut self.lms,
            &mut self.pcm,
        );
        self.pcm_start = 0;
        self.pcm_frames = header.samples;
        Ok(true)
    }
}

impl AudioDecoder for QoaDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let channels = usize::from(self.channels);
        let wanted = max_frames.min(output.len() / channels);
        let mut written = 0;
        while written < wanted {
            if self.pcm_start == self.pcm_frames {
                if !self.decode_frame(self.next_frame)? {
                    break;
                }
                self.next_frame += 1;
            }
            let frames = (self.pcm_frames - self.pcm_start).min(wanted - written);
            let src = self.pcm_start * channels;
            let dst = written * channels;
            let len = frames * channels;
            output[dst..dst + len].copy_from_slice(&self.pcm[src..src + len]);
            self.pcm_start += frames;
            written += frames;
        }
        Ok(written)
    }

    /// Frames are a fixed `FRAME_LEN` samples, so the target's frame index and
    /// offset within it come straight from division.
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let frame = sample_position.min(self.total_frames);
        let index = (frame / FRAME_LEN as u64) as usize;
        let within = (frame % FRAME_LEN as u64) as usize;
        self.pcm_start = 0;
        self.pcm_frames = 0;
        if index < self.frame_count {
            if !self.decode_frame(index)? {
                return Err(decode_error("QOA frame could not be decoded"));
            }
            self.pcm_start = within;
            self.next_frame = index + 1;
        } else {
            self.next_frame = index;
        }
        Ok(frame)
    }

    fn total_frames(&self) -> Option<u64> {
        Some(self.total_frames)
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }
}

pub struct QoaLoader;

impl AssetLoader for QoaLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        load_clip(bytes, ctx, AudioCodec::Qoa, "QOA", "qoa", QoaDecoder::new)
    }

    fn extensions(&self) -> &[&str] {
        &["qoa"]
    }
}

#[cfg(test)]
#[path = "../tests/stream/qoa/mod.rs"]
mod tests;
