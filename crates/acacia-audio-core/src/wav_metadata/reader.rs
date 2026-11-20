use crate::memory::AudioMemoryInternal;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use super::{AudioClipMetadata, AudioError, decode_error, plan::Plan};
use crate::{AudioMemory, AudioMemoryCategory};

const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;

pub trait WavMetadataInternal: Sized {
    fn from_wav_reader(
        reader: &mut (impl Read + Seek),
        frames: u64,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError>;
}

impl WavMetadataInternal for AudioClipMetadata {
    fn from_wav_reader(
        reader: &mut (impl Read + Seek),
        frames: u64,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let mut capacity = 12usize;
        scan(reader, |_, _, size| {
            capacity = capacity
                .checked_add(8 + size + size % 2)
                .filter(|bytes| *bytes <= MAX_METADATA_BYTES)
                .ok_or_else(|| decode_error("WAV metadata exceeds memory limits"))?;
            Ok(())
        })?;
        let _staging = memory.reserve(AudioMemoryCategory::Dsp, capacity as u64)?;
        let mut metadata = Vec::with_capacity(capacity);
        metadata.extend_from_slice(b"RIFF\0\0\0\0WAVE");
        scan(reader, |reader, chunk, size| {
            let end = metadata.len() + 8 + size + size % 2;
            if end > capacity {
                return Err(decode_error("WAV metadata changed beyond its reservation"));
            }
            metadata.extend_from_slice(&chunk);
            let start = metadata.len();
            metadata.resize(start + size, 0);
            reader.read_exact(&mut metadata[start..])?;
            if size % 2 != 0 {
                metadata.push(0);
            }
            Ok(())
        })?;
        let length = (metadata.len() - 8) as u32;
        metadata[4..8].copy_from_slice(&length.to_le_bytes());
        let plan = Plan::inspect(&metadata)?;
        memory.allocate_metadata(plan.working_bytes(), || plan.build(frames))
    }
}

fn scan<R: Read + Seek>(
    reader: &mut R,
    mut visit: impl FnMut(&mut R, [u8; 8], usize) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0; 12];
    reader.read_exact(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Err(decode_error("metadata source is not RIFF/WAVE"));
    }
    let end = 8 + u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap()));
    if end < 12 || end > reader.seek(SeekFrom::End(0))? {
        return Err(decode_error("WAV RIFF payload is truncated"));
    }
    reader.seek(SeekFrom::Start(12))?;
    let mut position = 12;
    while position < end {
        if end - position < 8 {
            return Err(decode_error("WAV chunk header is truncated"));
        }
        let mut chunk = [0; 8];
        reader.read_exact(&mut chunk)?;
        let length = u64::from(u32::from_le_bytes(chunk[4..].try_into().unwrap()));
        let next = position + 8 + length + length % 2;
        if next > end {
            return Err(decode_error("WAV chunk is truncated"));
        }
        let keep = match &chunk[..4] {
            b"fmt " | b"cue " | b"smpl" => true,
            b"LIST" if length >= 4 => {
                let mut kind = [0; 4];
                reader.read_exact(&mut kind)?;
                reader.seek(SeekFrom::Current(-4))?;
                kind == *b"adtl"
            }
            _ => false,
        };
        if keep {
            let size = usize::try_from(length)
                .ok()
                .filter(|size| *size <= MAX_METADATA_BYTES)
                .ok_or_else(|| decode_error("WAV metadata exceeds memory limits"))?;
            visit(reader, chunk, size)?;
        }
        reader.seek(SeekFrom::Start(next))?;
        position = next;
    }
    Ok(())
}
