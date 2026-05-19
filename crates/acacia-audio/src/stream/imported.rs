use std::sync::Arc;

use crate::{AudioClipLoadType, AudioCodec, AudioError};

pub const IMPORTED_AUDIO_MAGIC: &[u8; 4] = b"AAUD";
pub const IMPORTED_AUDIO_VERSION_V1: u32 = 1;

pub const IMPORTED_AUDIO_HEADER_LEN: usize = 36;

#[derive(Clone, Debug)]
pub struct ImportedAudioBytes {
    pub codec: AudioCodec,
    pub load_type: AudioClipLoadType,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub encoded: Arc<[u8]>,
}

pub fn parse_imported_audio(bytes: &[u8]) -> Option<Result<ImportedAudioBytes, AudioError>> {
    if !bytes.starts_with(IMPORTED_AUDIO_MAGIC) {
        return None;
    }
    Some(parse_imported_audio_inner(bytes))
}

pub fn write_imported_audio_header(
    codec: AudioCodec,
    load_type: AudioClipLoadType,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    encoded_len: usize,
    out: &mut Vec<u8>,
) -> Result<(), AudioError> {
    let encoded_len = u32::try_from(encoded_len)
        .map_err(|_| AudioError::Decode("audio source is too large to import".to_string()))?;
    out.extend_from_slice(IMPORTED_AUDIO_MAGIC);
    out.extend_from_slice(&IMPORTED_AUDIO_VERSION_V1.to_le_bytes());
    out.extend_from_slice(&codec_to_u32(codec).to_le_bytes());
    out.extend_from_slice(&load_type_to_u32(load_type).to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(channels as u32).to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(&encoded_len.to_le_bytes());
    Ok(())
}

fn parse_imported_audio_inner(bytes: &[u8]) -> Result<ImportedAudioBytes, AudioError> {
    if bytes.len() < IMPORTED_AUDIO_HEADER_LEN {
        return Err(AudioError::Decode(
            "imported audio header is truncated".to_string(),
        ));
    }

    let version = read_u32(bytes, 4)?;
    if version != IMPORTED_AUDIO_VERSION_V1 {
        return Err(AudioError::Decode(format!(
            "unsupported imported audio version {version}; expected v1"
        )));
    }

    let codec = codec_from_u32(read_u32(bytes, 8)?)?;
    let load_type = load_type_from_u32(read_u32(bytes, 12)?)?;
    let sample_rate = read_u32(bytes, 16)?;
    let channels = read_u32(bytes, 20)?;
    let channels = u16::try_from(channels)
        .map_err(|_| AudioError::Decode("imported audio channel count is invalid".to_string()))?;
    let frames = read_u64(bytes, 24)?;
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
        encoded: Arc::from(&bytes[IMPORTED_AUDIO_HEADER_LEN..data_end]),
    })
}

fn codec_to_u32(codec: AudioCodec) -> u32 {
    match codec {
        AudioCodec::Wav => 0,
        AudioCodec::Vorbis => 1,
    }
}

fn codec_from_u32(value: u32) -> Result<AudioCodec, AudioError> {
    match value {
        0 => Ok(AudioCodec::Wav),
        1 => Ok(AudioCodec::Vorbis),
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
mod tests {
    use super::*;

    fn imported_header() -> Vec<u8> {
        let mut bytes = Vec::new();
        write_imported_audio_header(
            AudioCodec::Wav,
            AudioClipLoadType::Buffer,
            48_000,
            2,
            0,
            0,
            &mut bytes,
        )
        .unwrap();
        bytes
    }

    #[test]
    fn imported_audio_writes_v1() {
        let bytes = imported_header();
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            IMPORTED_AUDIO_VERSION_V1
        );
        assert!(parse_imported_audio(&bytes).unwrap().is_ok());
    }

    #[test]
    fn imported_audio_rejects_unsupported_version() {
        const UNSUPPORTED_VERSION: u32 = u32::MAX;
        let mut bytes = imported_header();
        bytes[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());
        let error = parse_imported_audio(&bytes).unwrap().unwrap_err();
        assert!(error.to_string().contains(&format!(
            "unsupported imported audio version {UNSUPPORTED_VERSION}; expected v1"
        )));
    }
}
