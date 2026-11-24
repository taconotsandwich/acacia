//! Ogg Opus decoding: `ogg` demuxes the pages and `ropus` decodes one packet
//! at a time into a fixed maximum-frame buffer, the way the video crate's
//! soundtrack decoder does. Output is always 48 kHz; the encoder's pre-skip
//! is dropped and the stream's end granule trims the final packet's padding.

use std::sync::Arc;

use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::stream::decoder::AudioDecoder;
use crate::stream::load_clip;
use crate::stream::probe::{OPUS_SAMPLE_RATE, OpusHead, parse_opus_head};
use crate::stream::source::{DecoderSource, ReadLimit, StreamReader, StreamSource};
use acacia_audio_core::AudioCodec;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::error::AudioError;
use acacia_audio_core::error::decode_error;

/// Opus always decodes at this rate, regardless of its recorded input rate.
pub const OUTPUT_SAMPLE_RATE: u32 = OPUS_SAMPLE_RATE;

/// The longest frame Opus can carry, 120 ms at 48 kHz, per channel.
pub const MAX_FRAME_SAMPLES: usize = 5_760;

/// RFC 7845 requires at least 80 ms of decoder preroll after a random seek.
const SEEK_PREROLL_SAMPLES: u64 = 3_840;

type Reader = ogg::PacketReader<StreamReader>;

pub struct OpusDecoder {
    source: DecoderSource,
    reader: Reader,
    decoder: ropus::Decoder,
    serial: u32,
    layout: ropus::Channels,
    output_gain: i32,
    channels: u16,
    pre_skip: u64,
    end_granule: Option<u64>,
    frame: Vec<f32>,
    pending_start: usize,
    pending_frames: usize,
    /// Decoded frames still to drop before output: the pre-skip, or the
    /// distance from a page start to a seek target.
    skip: u64,
    /// Stream position of the next frame to output, pre-skip included.
    granule: u64,
}

fn opus_channels(head: &OpusHead) -> Result<ropus::Channels, AudioError> {
    let layout = match head.channels {
        1 => ropus::Channels::Mono,
        2 => ropus::Channels::Stereo,
        other => {
            return Err(AudioError::UnsupportedFormat(format!(
                "Opus with {other} channels needs the multistream decoder"
            )));
        }
    };
    if head.mapping_family != 0 {
        let family = head.mapping_family;
        return Err(AudioError::UnsupportedFormat(format!(
            "Opus channel mapping family {family} needs the multistream decoder"
        )));
    }
    Ok(layout)
}

fn new_decoder(layout: ropus::Channels, output_gain: i32) -> Result<ropus::Decoder, AudioError> {
    let mut decoder = ropus::Decoder::new(OUTPUT_SAMPLE_RATE, layout)
        .map_err(|e| AudioError::Decode(format!("open Opus decoder: {e:?}")))?;
    decoder
        .set_gain(output_gain)
        .map_err(|e| AudioError::Decode(format!("set Opus output gain: {e:?}")))?;
    Ok(decoder)
}

fn ogg_error(error: ogg::OggReadError) -> AudioError {
    AudioError::Decode(format!("Ogg: {error}"))
}

/// The next packet of logical stream `serial`, skipping any multiplexed others.
fn read_stream_packet(reader: &mut Reader, serial: u32) -> Result<Option<ogg::Packet>, AudioError> {
    loop {
        match reader.read_packet().map_err(ogg_error)? {
            Some(packet) if packet.stream_serial() != serial => continue,
            packet => return Ok(packet),
        }
    }
}

impl OpusDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }

    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        Self::from_configured_source(DecoderSource::new(source, ReadLimit::default()))
    }

    pub(crate) fn from_configured_source(source: DecoderSource) -> Result<Self, AudioError> {
        let mut reader = Reader::new(source.open()?);
        let head_packet = reader
            .read_packet()
            .map_err(ogg_error)?
            .ok_or_else(|| decode_error("Ogg stream has no packets"))?;
        let head = parse_opus_head(&head_packet.data)?;
        source.validate_format(OUTPUT_SAMPLE_RATE, head.channels)?;
        let serial = head_packet.stream_serial();
        let layout = opus_channels(&head)?;
        let tags = read_stream_packet(&mut reader, serial)?
            .ok_or_else(|| decode_error("Ogg Opus stream ends before its OpusTags packet"))?;
        if !tags.data.starts_with(b"OpusTags") {
            return Err(decode_error("Ogg Opus stream has no OpusTags packet"));
        }
        let decoder = new_decoder(layout, head.output_gain)?;
        let end_granule = source.ogg_end(serial);
        Ok(Self {
            source,
            reader,
            decoder,
            serial,
            layout,
            output_gain: head.output_gain,
            channels: head.channels,
            pre_skip: u64::from(head.pre_skip),
            end_granule,
            frame: vec![0.0; MAX_FRAME_SAMPLES * usize::from(head.channels)],
            pending_start: 0,
            pending_frames: 0,
            skip: u64::from(head.pre_skip),
            granule: 0,
        })
    }

    /// Decode one packet into `frame`, dropping the skip prefix and anything
    /// past the end granule. Returns the frame count left pending for output,
    /// or an error when the packet does not decode.
    fn decode_packet(&mut self, data: &[u8]) -> Result<usize, AudioError> {
        let decoded = self
            .decoder
            .decode_float(data, &mut self.frame, ropus::DecodeMode::Normal)
            .map_err(|error| AudioError::Decode(format!("decode Opus packet: {error:?}")))?;
        if decoded > MAX_FRAME_SAMPLES {
            return Err(decode_error("Opus packet exceeds the maximum frame size"));
        }
        let drop = self.skip.min(decoded as u64) as usize;
        self.skip -= drop as u64;
        self.granule += drop as u64;
        let mut available = decoded - drop;
        if let Some(end) = self.end_granule {
            let remaining = usize::try_from(end.saturating_sub(self.granule)).unwrap_or(usize::MAX);
            available = available.min(remaining);
        }
        self.pending_start = drop;
        self.pending_frames = available;
        Ok(available)
    }

    /// Pull packets until one leaves frames pending; false at end of stream.
    fn next_packet(&mut self) -> Result<bool, AudioError> {
        loop {
            if self.end_granule.is_some_and(|end| self.granule >= end) {
                return Ok(false);
            }
            let packet = match read_stream_packet(&mut self.reader, self.serial) {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(error) => return Err(error),
            };
            if packet.last_in_stream() {
                self.end_granule = Some(packet.absgp_page());
            }
            match self.decode_packet(&packet.data)? {
                0 => continue,
                _ => return Ok(true),
            }
        }
    }
}

impl AudioDecoder for OpusDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let channels = usize::from(self.channels);
        let wanted = max_frames.min(output.len() / channels);
        let mut written = 0;
        while written < wanted {
            if self.pending_frames == 0 && !self.next_packet()? {
                break;
            }
            let frames = self.pending_frames.min(wanted - written);
            let src = self.pending_start * channels;
            let dst = written * channels;
            let len = frames * channels;
            output[dst..dst + len].copy_from_slice(&self.frame[src..src + len]);
            self.pending_start += frames;
            self.pending_frames -= frames;
            self.granule += frames as u64;
            written += frames;
        }
        Ok(written)
    }

    /// Reset the decoder and rescan the pages. Pages before the required Opus
    /// preroll are skipped, then packets are decoded and dropped through the
    /// exact target so predictor state has time to recover.
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let target = match self.total_frames() {
            Some(total) => sample_position.min(total),
            None => sample_position,
        };
        let target_granule = target.saturating_add(self.pre_skip);
        let preroll_granule = target_granule.saturating_sub(SEEK_PREROLL_SAMPLES);
        self.reader = Reader::new(self.source.open()?);
        self.decoder = new_decoder(self.layout, self.output_gain)?;
        self.pending_start = 0;
        self.pending_frames = 0;
        for _ in 0..2 {
            read_stream_packet(&mut self.reader, self.serial)?
                .ok_or_else(|| decode_error("Ogg Opus stream lost its header packets"))?;
        }
        let mut page_start = 0u64;
        loop {
            let Some(packet) = read_stream_packet(&mut self.reader, self.serial)? else {
                self.granule = page_start;
                self.skip = 0;
                return Ok(page_start.saturating_sub(self.pre_skip));
            };
            if packet.absgp_page() <= preroll_granule {
                if packet.last_in_page() {
                    page_start = packet.absgp_page();
                }
                continue;
            }
            self.granule = page_start;
            self.skip = target_granule - page_start;
            self.decode_packet(&packet.data)?;
            return Ok(target);
        }
    }

    fn total_frames(&self) -> Option<u64> {
        self.end_granule
            .map(|end| end.saturating_sub(self.pre_skip))
    }

    fn sample_rate(&self) -> u32 {
        OUTPUT_SAMPLE_RATE
    }

    fn channels(&self) -> u16 {
        self.channels
    }
}

pub struct OpusLoader;

impl AssetLoader for OpusLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        load_clip(
            bytes,
            ctx,
            AudioCodec::Opus,
            "Opus",
            "opus",
            OpusDecoder::new,
        )
    }

    fn extensions(&self) -> &[&str] {
        &["opus"]
    }
}

#[cfg(test)]
#[path = "../tests/stream/opus/mod.rs"]
mod tests;
