use super::decoder::AudioDecoder;
use super::load_clip;
use super::source::{DecoderSource, ReadLimit, StreamReader, StreamSource};
use acacia_audio_core::error::AudioError;
use acacia_audio_core::error::decode_error;
use acacia_audio_core::{AudioClip, AudioCodec};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::sync::Arc;

type Reader = lewton::inside_ogg::OggStreamReader<StreamReader>;
pub struct VorbisDecoder {
    source: DecoderSource,
    reader: Reader,
    packet: Vec<i16>,
    packet_start: usize,
    position: u64,
    total_frames: Option<u64>,
    sample_rate: u32,
    channels: u16,
}
impl VorbisDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }
    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        Self::from_configured_source(DecoderSource::new(source, ReadLimit::default()))
    }

    pub(crate) fn from_configured_source(source: DecoderSource) -> Result<Self, AudioError> {
        let reader =
            Reader::new(source.open()?).map_err(|error| AudioError::Decode(error.to_string()))?;
        if reader.ident_hdr.audio_channels == 0
            || reader.ident_hdr.audio_channels > 8
            || reader.ident_hdr.audio_sample_rate == 0
        {
            return Err(decode_error(
                "Vorbis channel count or sample rate is out of range",
            ));
        }
        let sample_rate = reader.ident_hdr.audio_sample_rate;
        let channels = u16::from(reader.ident_hdr.audio_channels);
        source.validate_format(sample_rate, channels)?;
        let total_frames = source.ogg_end(reader.stream_serial());
        Ok(Self {
            source,
            sample_rate,
            channels,
            reader,
            packet: Vec::new(),
            packet_start: 0,
            position: 0,
            total_frames,
        })
    }
}
impl AudioDecoder for VorbisDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let channels = usize::from(self.channels());
        let remaining = self.total_frames.map_or(usize::MAX, |total| {
            total.saturating_sub(self.position).min(usize::MAX as u64) as usize
        });
        let samples = max_frames.min(remaining).min(output.len() / channels) * channels;
        let mut written = 0;
        while written < samples {
            if self.packet_start == self.packet.len() {
                match self.reader.read_dec_packet_itl() {
                    Ok(Some(packet)) => {
                        if self.reader.ident_hdr.audio_sample_rate != self.sample_rate
                            || u16::from(self.reader.ident_hdr.audio_channels) != self.channels
                            || packet.capacity()
                                > super::decoder::storage::VORBIS_BLOCK_FRAMES * channels
                        {
                            return Err(decode_error(
                                "Vorbis stream changes format or exceeds block capacity",
                            ));
                        }
                        self.packet = packet;
                        self.packet_start = 0;
                    }
                    Ok(None) => break,
                    Err(error) => return Err(AudioError::Decode(error.to_string())),
                }
                if self.packet.is_empty() {
                    continue;
                }
            }
            let count = (samples - written).min(self.packet.len() - self.packet_start);
            for (target, sample) in output[written..written + count]
                .iter_mut()
                .zip(&self.packet[self.packet_start..self.packet_start + count])
            {
                *target = f32::from(*sample) / 32768.0;
            }
            written += count;
            self.packet_start += count;
        }
        self.position += (written / channels) as u64;
        Ok(written / channels)
    }
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let target = self
            .total_frames
            .map_or(sample_position, |total| total.min(sample_position));
        if target < self.position {
            let reader = Reader::new(self.source.open()?)
                .map_err(|error| AudioError::Decode(error.to_string()))?;
            if reader.ident_hdr.audio_sample_rate != self.sample_rate
                || u16::from(reader.ident_hdr.audio_channels) != self.channels
            {
                return Err(decode_error("Vorbis stream changes format"));
            }
            self.reader = reader;
            self.packet.clear();
            self.packet_start = 0;
            self.position = 0;
        }
        let channels = usize::from(self.channels());
        let mut scratch = [0.0; 1024 * 8];
        while self.position < target {
            let frames = (target - self.position).min(1024) as usize;
            if self.decode(&mut scratch[..frames * channels], frames)? == 0 {
                break;
            }
        }
        Ok(self.position)
    }
    fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
}

pub struct VorbisLoader;
impl AssetLoader for VorbisLoader {
    type Asset = AudioClip;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        load_clip(
            bytes,
            ctx,
            AudioCodec::Vorbis,
            "Vorbis",
            "ogg",
            VorbisDecoder::new,
        )
    }
    fn extensions(&self) -> &[&str] {
        &["ogg"]
    }
}
#[cfg(test)]
#[path = "../tests/stream/vorbis/mod.rs"]
mod tests;
