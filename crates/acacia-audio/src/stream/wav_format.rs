use std::io::{Read, Seek, SeekFrom};

use super::decode_error;
use crate::AudioError;

pub(super) struct WavFormat {
    #[cfg(feature = "wav")]
    pub speaker_layout: Option<crate::SpeakerLayout>,
    pub sample_rate: u32,
    pub channels: u16,
    pub bytes_per_sample: usize,
    #[cfg(feature = "wav")]
    pub float: bool,
}

impl WavFormat {
    pub fn read(reader: &mut (impl Read + Seek)) -> Result<(Self, u64, u64), AudioError> {
        let mut header = [0; 12];
        reader.read_exact(&mut header).map_err(io_error)?;
        if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
            return Err(decode_error("audio source is not RIFF/WAVE"));
        }
        let riff_end = u64::from(u32_at(&header, 4)) + 8;
        let mut position = 12u64;
        let mut format = None;
        while position + 8 <= riff_end {
            let mut header = [0; 8];
            reader.read_exact(&mut header).map_err(io_error)?;
            let length = u64::from(u32_at(&header, 4));
            position += 8;
            if position + length > riff_end {
                return Err(decode_error("WAV chunk exceeds RIFF length"));
            }
            match &header[..4] {
                b"fmt " => {
                    if format.is_some() || length < 16 {
                        return Err(decode_error("WAV format chunk is invalid or repeated"));
                    }
                    let mut bytes = [0; 40];
                    let read = (length as usize).min(bytes.len());
                    reader.read_exact(&mut bytes[..read]).map_err(io_error)?;
                    format = Some(Self::parse(&bytes[..read], length)?);
                }
                b"data" => {
                    let format = format.ok_or_else(|| decode_error("WAV data precedes format"))?;
                    let frame_bytes = u64::from(format.channels) * format.bytes_per_sample as u64;
                    if length % frame_bytes != 0 {
                        return Err(decode_error("WAV data contains an incomplete frame"));
                    }
                    return Ok((format, position, length / frame_bytes));
                }
                _ => {}
            }
            position += length + length % 2;
            reader.seek(SeekFrom::Start(position)).map_err(io_error)?;
        }
        Err(decode_error("WAV has no audio data chunk"))
    }

    pub(super) fn parse(bytes: &[u8], length: u64) -> Result<Self, AudioError> {
        if bytes.len() < 16 || length < 16 {
            return Err(decode_error("WAV format chunk is truncated"));
        }
        let tag = u16_at(bytes, 0);
        let channels = u16_at(bytes, 2);
        let sample_rate = u32_at(bytes, 4);
        let frame_bytes = u16_at(bytes, 12);
        let bits = u16_at(bytes, 14);
        if channels == 0
            || usize::from(channels) > crate::MAX_AUDIO_CHANNELS
            || sample_rate == 0
            || ![8, 16, 24, 32].contains(&bits)
            || frame_bytes != channels * (bits / 8)
            || Some(u32_at(bytes, 8)) != sample_rate.checked_mul(u32::from(frame_bytes))
        {
            return Err(decode_error("WAV sample format is invalid"));
        }
        let (tag, mask) = if tag == 0xfffe {
            if bytes.len() < 40
                || u16_at(bytes, 16) < 22
                || u64::from(u16_at(bytes, 16)) + 18 > length
                || u16_at(bytes, 18) > bits
                || bytes[26..40] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
            {
                return Err(decode_error("WAV extensible format is invalid"));
            }
            let mask = u32_at(bytes, 20);
            (u16_at(bytes, 24), mask)
        } else {
            (tag, 0)
        };
        if mask != 0
            && (mask.count_ones() != u32::from(channels) || mask >> crate::Speaker::ALL.len() != 0)
        {
            return Err(decode_error(
                "WAV speaker mask contains unknown speakers or does not match channels",
            ));
        }
        if ![1, 3].contains(&tag) || (tag == 3 && bits != 32) {
            return Err(decode_error(
                "WAV requires integer PCM or 32-bit float samples",
            ));
        }
        Ok(Self {
            #[cfg(feature = "wav")]
            speaker_layout: (mask != 0)
                .then(|| crate::SpeakerLayout::from_wave_mask(mask, channels))
                .transpose()?,
            sample_rate,
            channels,
            bytes_per_sample: usize::from(bits / 8),
            #[cfg(feature = "wav")]
            float: tag == 3,
        })
    }

    #[cfg(feature = "wav")]
    pub fn sample(&self, bytes: &[u8]) -> f32 {
        if self.float {
            let value = f32::from_le_bytes(bytes.try_into().unwrap());
            return if value.is_finite() { value } else { 0.0 };
        }
        match bytes.len() {
            1 => (f32::from(bytes[0]) - 128.0) / 128.0,
            2 => f32::from(i16::from_le_bytes(bytes.try_into().unwrap())) / 32768.0,
            3 => {
                (i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) as f64 / 2147483648.0) as f32
            }
            4 => (i32::from_le_bytes(bytes.try_into().unwrap()) as f64 / 2147483648.0) as f32,
            _ => unreachable!("validated PCM container"),
        }
    }
}

pub(super) fn io_error(error: std::io::Error) -> AudioError {
    AudioError::Decode(error.to_string())
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
