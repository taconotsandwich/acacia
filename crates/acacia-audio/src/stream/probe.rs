//! Container inspection for importers. Header parsing and MP3 demuxing need no
//! PCM decoders, so every feature shape reports the same metadata whether or
//! not the runtime can decode the clip.

use crate::error::AudioError;
use crate::stream::decode_error;
use crate::AudioCodec;

/// Opus decodes at 48 kHz whatever rate its header records, so a probe
/// reports the rate the decoder will produce.
pub const OPUS_SAMPLE_RATE: u32 = 48_000;

const OGG_HEADER_LEN: usize = 27;
const OGG_EOS: u8 = 0x04;
const OPUS_HEAD_LEN: usize = 19;
const VORBIS_IDENT_LEN: usize = 30;
const QOA_FRAME_SAMPLES: usize = 5_120;
const QOA_SLICE_SAMPLES: usize = 20;
const QOA_FRAME_HEADER_LEN: usize = 8;
const QOA_LMS_BYTES: usize = 16;
const QOA_SLICE_BYTES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioProbe {
    pub codec: AudioCodec,
    pub sample_rate: u32,
    pub channels: u16,
    pub total_frames: Option<u64>,
}

pub fn probe(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    if bytes.starts_with(b"RIFF") {
        probe_wav(bytes)
    } else if bytes.starts_with(b"fLaC") {
        probe_flac(bytes)
    } else if bytes.starts_with(b"qoaf") {
        probe_qoa(bytes)
    } else if bytes.starts_with(b"OggS") {
        probe_ogg(bytes)
    } else if bytes.starts_with(b"ID3") || bytes.first() == Some(&0xff) {
        super::mp3::probe_mp3(bytes)
    } else {
        Err(AudioError::UnsupportedFormat(
            "unrecognized audio container".to_string(),
        ))
    }
}

fn probe_wav(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    if bytes.get(8..12) != Some(&b"WAVE"[..]) {
        return Err(decode_error("RIFF file is not WAVE"));
    }
    let mut offset = 12;
    let mut format = None;
    let mut data_len = None;
    while let Some(header) = bytes.get(offset..).and_then(|tail| tail.get(..8)) {
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = offset + 8;
        if &header[..4] == b"fmt " {
            if len < 16 {
                return Err(decode_error("WAV fmt chunk is too short"));
            }
            let fmt = bytes
                .get(body..)
                .and_then(|tail| tail.get(..16))
                .ok_or_else(|| decode_error("WAV fmt chunk is truncated"))?;
            let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            let block_align = u16::from_le_bytes([fmt[12], fmt[13]]);
            format = Some((channels, sample_rate, block_align));
        } else if &header[..4] == b"data" {
            data_len = Some(len);
        }
        offset = body
            .checked_add(len)
            .and_then(|end| end.checked_add(len & 1))
            .ok_or_else(|| decode_error("WAV chunk length overflows the input"))?;
    }
    let (channels, sample_rate, block_align) =
        format.ok_or_else(|| decode_error("WAV file has no fmt chunk"))?;
    if channels == 0 || sample_rate == 0 || block_align == 0 {
        return Err(decode_error("WAV fmt chunk is invalid"));
    }
    Ok(AudioProbe {
        codec: AudioCodec::Wav,
        sample_rate,
        channels,
        total_frames: data_len.map(|len| (len / usize::from(block_align)) as u64),
    })
}

fn probe_flac(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    // "fLaC", the 4-byte block header, then the 34-byte STREAMINFO block that
    // the format requires first.
    let info = bytes
        .get(4..42)
        .ok_or_else(|| decode_error("FLAC STREAMINFO block is truncated"))?;
    if info[0] & 0x7F != 0 || info[1..4] != [0, 0, 34] {
        return Err(decode_error("FLAC stream does not start with STREAMINFO"));
    }
    let info = &info[4..];
    let sample_rate =
        (u32::from(info[10]) << 12) | (u32::from(info[11]) << 4) | (u32::from(info[12]) >> 4);
    let channels = u16::from((info[12] >> 1) & 0x7) + 1;
    let total = (u64::from(info[13] & 0x0F) << 32)
        | u64::from(u32::from_be_bytes([info[14], info[15], info[16], info[17]]));
    if sample_rate == 0 {
        return Err(decode_error("FLAC sample rate is zero"));
    }
    Ok(AudioProbe {
        codec: AudioCodec::Flac,
        sample_rate,
        channels,
        total_frames: (total != 0).then_some(total),
    })
}

fn probe_qoa(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    let header = bytes
        .get(4..16)
        .ok_or_else(|| decode_error("QOA header is truncated"))?;
    let total = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let channels = u16::from(header[4]);
    let sample_rate = u32::from_be_bytes([0, header[5], header[6], header[7]]);
    let frame_samples = usize::from(u16::from_be_bytes([header[8], header[9]]));
    let frame_size = usize::from(u16::from_be_bytes([header[10], header[11]]));
    if channels == 0 || sample_rate == 0 {
        return Err(decode_error(
            "QOA frame header has no channels or sample rate",
        ));
    }
    if frame_samples == 0 || frame_samples > QOA_FRAME_SAMPLES {
        return Err(decode_error("QOA frame sample count is out of range"));
    }
    if total != 0 && frame_samples != (total as usize).min(QOA_FRAME_SAMPLES) {
        return Err(decode_error(
            "QOA first frame sample count does not match the header total",
        ));
    }
    let slices = frame_samples.div_ceil(QOA_SLICE_SAMPLES);
    let expected_size =
        QOA_FRAME_HEADER_LEN + usize::from(channels) * (QOA_LMS_BYTES + slices * QOA_SLICE_BYTES);
    if frame_size != expected_size {
        return Err(decode_error(
            "QOA frame size does not match its sample count",
        ));
    }
    let frame_end = 8usize
        .checked_add(frame_size)
        .ok_or_else(|| decode_error("QOA frame size overflows the input"))?;
    if bytes.len() < frame_end {
        return Err(decode_error("QOA first frame is truncated"));
    }
    Ok(AudioProbe {
        codec: AudioCodec::Qoa,
        sample_rate,
        channels,
        total_frames: (total != 0).then_some(u64::from(total)),
    })
}

pub(crate) struct OggPage<'a> {
    pub granule: u64,
    pub serial: u32,
    pub flags: u8,
    segments: &'a [u8],
    body: &'a [u8],
    /// Whole page length, header and body.
    pub len: usize,
}

impl OggPage<'_> {
    /// The bytes of the first packet starting on the page, up to its end or
    /// the page's end for one that continues on the next page.
    pub(crate) fn first_packet(&self) -> &[u8] {
        let mut len = 0;
        for &segment in self.segments {
            len += usize::from(segment);
            if segment < 255 {
                break;
            }
        }
        &self.body[..len]
    }
}

pub(crate) fn parse_ogg_page(bytes: &[u8], offset: usize) -> Option<OggPage<'_>> {
    let header = bytes.get(offset..offset + OGG_HEADER_LEN)?;
    if &header[..4] != b"OggS" || header[4] != 0 {
        return None;
    }
    let granule = u64::from_le_bytes(header[6..14].try_into().ok()?);
    let serial = u32::from_le_bytes(header[14..18].try_into().ok()?);
    let segment_count = usize::from(header[26]);
    let segments_start = offset + OGG_HEADER_LEN;
    let segments = bytes.get(segments_start..segments_start + segment_count)?;
    let body_len: usize = segments.iter().map(|&segment| usize::from(segment)).sum();
    let body_start = segments_start + segment_count;
    let body = bytes.get(body_start..body_start + body_len)?;
    Some(OggPage {
        granule,
        serial,
        flags: header[5],
        segments,
        body,
        len: OGG_HEADER_LEN + segment_count + body_len,
    })
}

/// The granule position of logical stream `serial`'s end-of-stream page, or
/// None when the bytes stop before it.
pub(crate) fn ogg_stream_end(bytes: &[u8], serial: u32) -> Option<u64> {
    let mut offset = 0;
    let mut end = None;
    while let Some(page) = parse_ogg_page(bytes, offset) {
        if page.serial == serial && page.flags & OGG_EOS != 0 {
            end = Some(page.granule);
        }
        offset += page.len;
    }
    end
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpusHead {
    pub channels: u16,
    pub pre_skip: u16,
    pub output_gain: i32,
    pub mapping_family: u8,
}

pub(crate) fn parse_opus_head(packet: &[u8]) -> Result<OpusHead, AudioError> {
    if !packet.starts_with(b"OpusHead") {
        return Err(decode_error("Ogg stream does not start with OpusHead"));
    }
    let head = packet
        .get(..OPUS_HEAD_LEN)
        .ok_or_else(|| decode_error("OpusHead packet is truncated"))?;
    if head[8] >> 4 != 0 {
        let version = head[8];
        return Err(decode_error(&format!(
            "OpusHead version {version} is not supported"
        )));
    }
    let channels = u16::from(head[9]);
    if channels == 0 {
        return Err(decode_error("OpusHead has no channels"));
    }
    Ok(OpusHead {
        channels,
        pre_skip: u16::from_le_bytes([head[10], head[11]]),
        output_gain: i32::from(i16::from_le_bytes([head[16], head[17]])),
        mapping_family: head[18],
    })
}

fn probe_ogg(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    let page =
        parse_ogg_page(bytes, 0).ok_or_else(|| decode_error("Ogg first page is truncated"))?;
    let packet = page.first_packet();
    let end = ogg_stream_end(bytes, page.serial);
    if packet.starts_with(b"OpusHead") {
        let head = parse_opus_head(packet)?;
        return Ok(AudioProbe {
            codec: AudioCodec::Opus,
            sample_rate: OPUS_SAMPLE_RATE,
            channels: head.channels,
            total_frames: end.map(|granule| granule.saturating_sub(u64::from(head.pre_skip))),
        });
    }
    if packet.starts_with(b"\x01vorbis") {
        let ident = packet
            .get(..VORBIS_IDENT_LEN)
            .ok_or_else(|| decode_error("Vorbis identification header is truncated"))?;
        let channels = u16::from(ident[11]);
        let sample_rate = u32::from_le_bytes([ident[12], ident[13], ident[14], ident[15]]);
        if channels == 0 || sample_rate == 0 {
            return Err(decode_error(
                "Vorbis identification header has no channels or sample rate",
            ));
        }
        return Ok(AudioProbe {
            codec: AudioCodec::Vorbis,
            sample_rate,
            channels,
            total_frames: end,
        });
    }
    Err(AudioError::UnsupportedFormat(
        "Ogg stream is neither Opus nor Vorbis".to_string(),
    ))
}

#[cfg(test)]
#[path = "../tests/stream/probe/mod.rs"]
mod tests;
