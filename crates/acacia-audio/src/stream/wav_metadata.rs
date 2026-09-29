use std::collections::BTreeMap;

use super::decode_error;
use crate::{AudioClipMetadata, AudioCue, AudioError, AudioSampleLoop};

const MAX_ENTRIES: usize = 4096;
const MAX_TEXT_BYTES: usize = 1 << 20;
mod reader;

impl AudioClipMetadata {
    /// Read RIFF/WAVE cue, LIST/adtl label/note, and smpl loop chunks without
    /// decoding audio. Only flat data-chunk cues are supported. Invalid ranges,
    /// duplicate IDs and malformed metadata return a decode error.
    pub fn from_wav(bytes: &[u8], frames: u64) -> Result<Self, AudioError> {
        if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            return Err(decode_error("metadata source is not RIFF/WAVE"));
        }
        let end = 8usize
            .checked_add(u32_at(bytes, 4)? as usize)
            .ok_or_else(|| decode_error("WAV RIFF length overflow"))?;
        let payload = bytes
            .get(12..end)
            .ok_or_else(|| decode_error("WAV RIFF payload is truncated"))?;
        let mut metadata = Self::default();
        let mut format_seen = false;
        let mut labels = BTreeMap::new();
        let mut notes = BTreeMap::new();
        let mut text_bytes = 0usize;
        chunks(payload, |id, data| {
            match id {
                b"fmt " => {
                    if format_seen {
                        return Err(decode_error("WAV format chunk is repeated"));
                    }
                    format_seen = true;
                    metadata.speaker_layout =
                        super::wav_format::WavFormat::parse(data, data.len() as u64)?
                            .speaker_layout;
                }
                b"cue " => read_cues(data, frames, &mut metadata.cues)?,
                b"smpl" => read_loops(data, frames, &mut metadata.loops)?,
                b"LIST" if data.get(..4) == Some(b"adtl") => {
                    chunks(&data[4..], |id, data| {
                        let target = match id {
                            b"labl" => &mut labels,
                            b"note" => &mut notes,
                            _ => return Ok(()),
                        };
                        let id = u32_at(data, 0)?;
                        let text = &data[4..];
                        let length = text
                            .iter()
                            .position(|byte| *byte == 0)
                            .ok_or_else(|| decode_error("WAV cue text is not terminated"))?;
                        text_bytes = text_bytes.saturating_add(length);
                        if text_bytes > MAX_TEXT_BYTES || target.len() >= MAX_ENTRIES {
                            return Err(decode_error("WAV cue text exceeds metadata limits"));
                        }
                        if target
                            .insert(id, String::from_utf8_lossy(&text[..length]).into_owned())
                            .is_some()
                        {
                            return Err(decode_error("WAV cue text has a duplicate identifier"));
                        }
                        Ok(())
                    })?;
                }
                _ => {}
            }
            Ok(())
        })?;
        metadata.cues.sort_unstable_by_key(|cue| cue.id);
        if metadata
            .cues
            .windows(2)
            .any(|pair| pair[0].id == pair[1].id)
        {
            return Err(decode_error("WAV cue identifiers are not unique"));
        }
        for cue in &mut metadata.cues {
            cue.label = labels.remove(&cue.id).unwrap_or_default();
            cue.note = notes.remove(&cue.id).unwrap_or_default();
        }
        metadata
            .cues
            .sort_unstable_by_key(|cue| (cue.frame, cue.id));
        Ok(metadata)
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

fn chunks(
    mut bytes: &[u8],
    mut visit: impl FnMut(&[u8], &[u8]) -> Result<(), AudioError>,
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
#[path = "../tests/stream/wav_metadata.rs"]
mod tests;
