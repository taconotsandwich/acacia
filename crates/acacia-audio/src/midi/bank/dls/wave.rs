use super::*;
use crate::AudioDecoder;
use crate::stream::{buffered::decode_buffered, source::StreamSource, wav::WavDecoder};

pub(super) struct Wave {
    pub offset: u32,
    pub clip: AudioClip,
    pub options: MidiSampleOptions,
}

pub(super) fn read_pool(bytes: &[u8], limits: MidiBankOptions) -> Result<Vec<Wave>, AudioError> {
    let mut waves = Vec::new();
    let mut decoded = 0u64;
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        if let Some((b"wave", data)) = chunk.list()? {
            if waves.len() >= limits.max_samples as usize {
                return Err(invalid("DLS sample count budget exceeded"));
            }
            waves.push(read(data, chunk.offset as u32, &mut decoded, limits)?);
        }
    }
    if waves.is_empty() {
        return Err(invalid("DLS wave pool is empty"));
    }
    Ok(waves)
}

fn read(
    bytes: &[u8],
    offset: u32,
    decoded: &mut u64,
    limits: MidiBankOptions,
) -> Result<Wave, AudioError> {
    let (mut format, mut pcm, mut sample_options) = (None, None, None);
    for chunk in Chunks::new(bytes) {
        let chunk = chunk?;
        match chunk.kind {
            b"fmt " => set_once(&mut format, chunk.data)?,
            b"data" => set_once(&mut pcm, chunk.data)?,
            b"wsmp" => set_once(&mut sample_options, chunk.data)?,
            _ => {}
        }
    }
    let format = required(format)?;
    let pcm = required(pcm)?;
    if u16_at(format, 0)? != 1 || u16_at(format, 2)? != 1 || ![8, 16].contains(&u16_at(format, 14)?)
    {
        return Err(unsupported(
            "DLS Level 1 samples require 8- or 16-bit mono PCM",
        ));
    }
    let width = usize::from(u16_at(format, 14)? / 8);
    if pcm.is_empty() || pcm.len() % width != 0 {
        return Err(invalid("DLS PCM is empty or has an incomplete frame"));
    }
    let frames = (pcm.len() / width) as u64;
    let retained = frames
        .checked_mul(4)
        .and_then(|size| decoded.checked_add(size))
        .filter(|size| *size <= u64::from(limits.max_decoded_bytes))
        .ok_or_else(|| invalid("DLS decoded PCM budget exceeded"))?;
    let options = sample_options
        .map(read_options)
        .transpose()?
        .unwrap_or_default();
    options.validate(frames)?;
    // Repackage only the WAV chunks needed by the shared decoder; DLS chunks
    // may arrive in any order, while the WAV reader expects fmt before data.
    let mut encoded = b"RIFF\0\0\0\0WAVE".to_vec();
    for (kind, data) in [(b"fmt ", format), (b"data", pcm)] {
        encoded.extend_from_slice(kind);
        encoded.extend_from_slice(&(data.len() as u32).to_le_bytes());
        encoded.extend_from_slice(data);
        if data.len() % 2 != 0 {
            encoded.push(0);
        }
    }
    let size = (encoded.len() - 8) as u32;
    encoded[4..8].copy_from_slice(&size.to_le_bytes());
    let mut decoder = WavDecoder::from_source(StreamSource::Bytes(encoded.into()))?;
    if decoder.total_frames() != Some(frames) {
        return Err(invalid("DLS sample frame count changed during decoding"));
    }
    let clip = decode_buffered(&mut decoder, Some(frames))?;
    *decoded = retained;
    Ok(Wave {
        offset,
        clip,
        options,
    })
}

pub(super) fn read_options(bytes: &[u8]) -> Result<MidiSampleOptions, AudioError> {
    let header = u32_at(bytes, 0)? as usize;
    if header < 20 || header > bytes.len() {
        return Err(invalid("DLS sample header is truncated"));
    }
    let root_key = u8::try_from(u16_at(bytes, 4)?)
        .map_err(|_| invalid("DLS unity note exceeds MIDI range"))?;
    let fine_tune_cents = f32::from(u16_at(bytes, 6)? as i16);
    let gain_db = (u32_at(bytes, 8)? as i32) as f32 / 655_360.0;
    let count = u32_at(bytes, 16)?;
    let loop_region = match count {
        0 => None,
        1 => {
            let size = u32_at(bytes, header)? as usize;
            if size < 16 || header.checked_add(size).is_none_or(|end| end > bytes.len()) {
                return Err(invalid("DLS loop structure is truncated"));
            }
            if u32_at(bytes, header + 4)? != 0 {
                return Err(unsupported("DLS loop type is not forward"));
            }
            Some(MidiSampleLoop {
                start_frame: u64::from(u32_at(bytes, header + 8)?),
                length_frames: u64::from(u32_at(bytes, header + 12)?),
            })
        }
        _ => {
            return Err(unsupported(
                "DLS samples with multiple loops are unsupported",
            ));
        }
    };
    Ok(MidiSampleOptions {
        root_key,
        fine_tune_cents,
        gain_db,
        loop_region,
    })
}
