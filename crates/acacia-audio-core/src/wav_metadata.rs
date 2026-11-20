use crate::error::decode_error;
use crate::{AudioClipMetadata, AudioCue, AudioError, AudioSampleLoop};

const MAX_ENTRIES: usize = 4096;
const MAX_TEXT_BYTES: usize = 1 << 20;
mod plan;
mod reader;
pub use reader::WavMetadataInternal;

impl AudioClipMetadata {
    /// Read RIFF/WAVE cue, LIST/adtl label/note, and smpl loop chunks without
    /// decoding audio. Only flat data-chunk cues are supported. Invalid ranges,
    /// duplicate IDs and malformed metadata return a decode error.
    pub fn from_wav(bytes: &[u8], frames: u64) -> Result<Self, AudioError> {
        plan::Plan::inspect(bytes)?.build(frames)
    }
}

fn read_cues(data: &[u8], frames: u64, cues: &mut Vec<AudioCue>) -> Result<(), AudioError> {
    let count = u32_at(data, 0)? as usize;
    let records = records(data, 4, count, cues.len())?;
    for record in records.as_chunks::<24>().0 {
        if &record[8..12] != b"data" || u32_at(record, 12)? != 0 || u32_at(record, 16)? != 0 {
            return Err(decode_error("WAV cue must address a flat data chunk"));
        }
        let frame = u64::from(u32_at(record, 20)?);
        if frame >= frames {
            return Err(decode_error("WAV cue position is outside the clip"));
        }
        cues.push(AudioCue {
            id: u32_at(record, 0)?,
            frame,
            ..Default::default()
        });
    }
    Ok(())
}

fn read_loops(
    data: &[u8],
    frames: u64,
    loops: &mut Vec<AudioSampleLoop>,
) -> Result<(), AudioError> {
    let count = u32_at(data, 28)? as usize;
    let sampler_bytes = u32_at(data, 32)? as usize;
    let records = records(data, 36, count, loops.len())?;
    let remaining = data.len() - 36 - records.len();
    if sampler_bytes > remaining {
        return Err(decode_error("WAV sampler data is truncated"));
    }
    for record in records.as_chunks::<24>().0 {
        let start = u64::from(u32_at(record, 8)?);
        let end = u64::from(u32_at(record, 12)?) + 1;
        if start >= end || end > frames {
            return Err(decode_error("WAV sample loop is outside the clip"));
        }
        let id = u32_at(record, 0)?;
        if loops.iter().any(|existing| existing.id == id) {
            return Err(decode_error("WAV sample loop identifiers are not unique"));
        }
        loops.push(AudioSampleLoop {
            id,
            kind: u32_at(record, 4)?,
            start,
            end,
            fraction: u32_at(record, 16)?,
            play_count: u32_at(record, 20)?,
        });
    }
    Ok(())
}

fn records(data: &[u8], offset: usize, count: usize, existing: usize) -> Result<&[u8], AudioError> {
    if count > MAX_ENTRIES.saturating_sub(existing) {
        return Err(decode_error(
            "WAV cue or loop count exceeds metadata limits",
        ));
    }
    data.get(offset..offset + count * 24)
        .ok_or_else(|| decode_error("WAV metadata records are truncated"))
}

fn chunks<'a>(
    mut bytes: &'a [u8],
    mut visit: impl FnMut(&'a [u8], &'a [u8]) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    while !bytes.is_empty() {
        let length = u32_at(bytes, 4)? as usize;
        let end = 8usize
            .checked_add(length)
            .ok_or_else(|| decode_error("WAV chunk length overflow"))?;
        let data = bytes
            .get(8..end)
            .ok_or_else(|| decode_error("WAV chunk is truncated"))?;
        visit(&bytes[..4], data)?;
        bytes = bytes
            .get(end..)
            .and_then(|tail| tail.get(length % 2..))
            .ok_or_else(|| decode_error("WAV chunk padding is truncated"))?;
    }
    Ok(())
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, AudioError> {
    bytes
        .get(offset..offset + 4)
        .map(|value| u32::from_le_bytes(value.try_into().unwrap()))
        .ok_or_else(|| decode_error("WAV metadata is truncated"))
}

#[cfg(test)]
#[path = "tests/wav_metadata.rs"]
mod tests;
