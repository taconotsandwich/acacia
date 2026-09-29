use std::io::{Read, Seek, SeekFrom};

use super::{AudioClipMetadata, AudioError, decode_error};

impl AudioClipMetadata {
    /// Read only metadata chunks from a file/stream. Audio data is skipped;
    /// the same parser validates cues and layouts for byte-backed assets.
    pub(crate) fn from_wav_reader(
        reader: &mut (impl Read + Seek),
        frames: u64,
    ) -> Result<Self, AudioError> {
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
        let mut metadata = header.to_vec();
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
                    .filter(|size| *size <= 4 * 1024 * 1024)
                    .ok_or_else(|| decode_error("WAV metadata exceeds memory limits"))?;
                if metadata.len() + size + 8 > 4 * 1024 * 1024 {
                    return Err(decode_error("WAV metadata exceeds memory limits"));
                }
                metadata.extend_from_slice(&chunk);
                let start = metadata.len();
                metadata.resize(start + size, 0);
                reader.read_exact(&mut metadata[start..])?;
                if length % 2 != 0 {
                    metadata.push(0);
                }
            }
            reader.seek(SeekFrom::Start(next))?;
            position = next;
        }
        let length = (metadata.len() - 8) as u32;
        metadata[4..8].copy_from_slice(&length.to_le_bytes());
        Self::from_wav(&metadata, frames)
    }
}
