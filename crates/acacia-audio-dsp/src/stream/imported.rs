use std::sync::Arc;

use acacia_audio_core::{AudioClipLoadType, AudioCodec, AudioError};

pub const IMPORTED_AUDIO_MAGIC: &[u8; 4] = b"AAUD";
pub const IMPORTED_AUDIO_VERSION: u32 = 2;

pub const IMPORTED_AUDIO_HEADER_LEN: usize = 40;

#[derive(Clone, Debug)]
pub struct ImportedAudioBytes {
    pub codec: AudioCodec,
    pub load_type: AudioClipLoadType,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub ambisonic_format: Option<acacia_audio_core::AmbisonicFormat>,
    pub encoded: Arc<[u8]>,
}

pub fn parse_imported_audio(bytes: &[u8]) -> Option<Result<ImportedAudioBytes, AudioError>> {
    if !bytes.starts_with(IMPORTED_AUDIO_MAGIC) {
        return None;
    }
    Some(parse_imported_audio_inner(bytes))
}

#[allow(clippy::too_many_arguments)]
pub fn write_imported_audio_header(
    codec: AudioCodec,
    load_type: AudioClipLoadType,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    encoded_len: usize,
    ambisonic_format: Option<acacia_audio_core::AmbisonicFormat>,
    out: &mut Vec<u8>,
) -> Result<(), AudioError> {
    if ambisonic_format.is_some() && channels != 4 {
        return Err(acacia_audio_core::channels::invalid(
            "ambisonic import requires four channels",
        ));
    }
    let encoded_len = u32::try_from(encoded_len)
        .map_err(|_| AudioError::Decode("audio source is too large to import".to_string()))?;
    out.extend_from_slice(IMPORTED_AUDIO_MAGIC);
    out.extend_from_slice(&IMPORTED_AUDIO_VERSION.to_le_bytes());
    out.extend_from_slice(&codec_to_u32(codec).to_le_bytes());
    out.extend_from_slice(&load_type_to_u32(load_type).to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(channels as u32).to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(&encoded_len.to_le_bytes());
    out.extend_from_slice(
        &ambisonic_format
            .map_or(0, |format| u32::from(format as u8) + 1)
            .to_le_bytes(),
    );
    Ok(())
}

fn parse_imported_audio_inner(bytes: &[u8]) -> Result<ImportedAudioBytes, AudioError> {
    if bytes.len() < IMPORTED_AUDIO_HEADER_LEN {
        return Err(AudioError::Decode(
            "imported audio header is truncated".to_string(),
        ));
    }

    let version = read_u32(bytes, 4)?;
    if version != IMPORTED_AUDIO_VERSION {
        return Err(AudioError::Decode(format!(
            "unsupported imported audio version {version}; expected {IMPORTED_AUDIO_VERSION}"
        )));
    }

    let codec = codec_from_u32(read_u32(bytes, 8)?)?;
    let load_type = load_type_from_u32(read_u32(bytes, 12)?)?;
    let sample_rate = read_u32(bytes, 16)?;
    let channels = read_u32(bytes, 20)?;
    let channels = u16::try_from(channels)
        .map_err(|_| AudioError::Decode("imported audio channel count is invalid".to_string()))?;
    let frames = read_u64(bytes, 24)?;
    let ambisonic_format = match read_u32(bytes, 36)? {
        0 => None,
        1 => Some(acacia_audio_core::AmbisonicFormat::Ambix),
        2 => Some(acacia_audio_core::AmbisonicFormat::Fuma),
        value => {
            return Err(AudioError::Decode(format!(
                "unsupported ambisonic format {value}"
            )));
        }
    };
    if ambisonic_format.is_some() && channels != 4 {
        return Err(acacia_audio_core::channels::invalid(
            "ambisonic import requires four channels",
        ));
    }
    let data_len = read_u32(bytes, 32)? as usize;
    let data_end = IMPORTED_AUDIO_HEADER_LEN
        .checked_add(data_len)
        .ok_or_else(|| AudioError::Decode("imported audio data length overflow".to_string()))?;
    if bytes.len() < data_end {
        return Err(AudioError::Decode(
            "imported audio data is truncated".to_string(),
        ));
    }

    Ok(ImportedAudioBytes {
        codec,
        load_type,
        sample_rate,
        channels,
        frames,
        ambisonic_format,
        encoded: Arc::from(&bytes[IMPORTED_AUDIO_HEADER_LEN..data_end]),
    })
}

fn codec_to_u32(codec: AudioCodec) -> u32 {
    match codec {
        AudioCodec::Wav => 0,
        AudioCodec::Vorbis => 1,
        AudioCodec::Opus => 2,
        AudioCodec::Flac => 3,
        AudioCodec::Qoa => 4,
        AudioCodec::Mp3 => 5,
    }
}

fn codec_from_u32(value: u32) -> Result<AudioCodec, AudioError> {
    match value {
        0 => Ok(AudioCodec::Wav),
        1 => Ok(AudioCodec::Vorbis),
        2 => Ok(AudioCodec::Opus),
        3 => Ok(AudioCodec::Flac),
        4 => Ok(AudioCodec::Qoa),
        5 => Ok(AudioCodec::Mp3),
        _ => Err(AudioError::Decode(format!(
            "unsupported imported audio codec {value}"
        ))),
    }
}

fn load_type_to_u32(load_type: AudioClipLoadType) -> u32 {
    match load_type {
        AudioClipLoadType::Buffer => 0,
        AudioClipLoadType::Streaming => 1,
    }
}

fn load_type_from_u32(value: u32) -> Result<AudioClipLoadType, AudioError> {
    match value {
        0 => Ok(AudioClipLoadType::Buffer),
        1 => Ok(AudioClipLoadType::Streaming),
        _ => Err(AudioError::Decode(format!(
            "unsupported imported audio load type {value}"
        ))),
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, AudioError> {
    let end = offset + 4;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| AudioError::Decode("imported audio header is truncated".to_string()))?;
    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, AudioError> {
    let end = offset + 8;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| AudioError::Decode("imported audio header is truncated".to_string()))?;
    Ok(u64::from_le_bytes(slice.try_into().unwrap()))
}

#[cfg(test)]
#[path = "../tests/stream/imported/mod.rs"]
mod tests;
