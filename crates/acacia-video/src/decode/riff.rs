//! Minimal, zero-dependency RIFF chunk reader (the container shape used by AVI
//! and WAV). Operates entirely over `&[u8]` slices and never panics on
//! truncated input — malformed chunks simply end iteration.

/// Read a little-endian `u32` at `off`, or `None` if out of bounds.
pub fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Read a little-endian `u16` at `off`, or `None` if out of bounds.
pub fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

/// A RIFF chunk: a 4-byte id and its payload (excluding the 8-byte header and
/// any trailing pad byte).
#[derive(Clone, Copy)]
pub struct Chunk<'a> {
    pub id: [u8; 4],
    pub data: &'a [u8],
}

impl<'a> Chunk<'a> {
    /// True when this chunk is a `LIST` container.
    pub fn is_list(&self) -> bool {
        &self.id == b"LIST"
    }

    /// For a `LIST` chunk, returns its form type (first 4 bytes) and the body
    /// holding the nested chunks. The body borrows the original buffer (`'a`),
    /// not `self`, so it can outlive the chunk during iteration.
    pub fn list_contents(&self) -> Option<([u8; 4], &'a [u8])> {
        if !self.is_list() || self.data.len() < 4 {
            return None;
        }
        let form = [self.data[0], self.data[1], self.data[2], self.data[3]];
        Some((form, &self.data[4..]))
    }
}

/// Iterates sibling chunks within a buffer (a RIFF/LIST body). Stops cleanly at
/// the first truncated header rather than panicking.
pub struct ChunkIter<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ChunkIter<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
}

impl<'a> Iterator for ChunkIter<'a> {
    type Item = Chunk<'a>;

    fn next(&mut self) -> Option<Chunk<'a>> {
        let id_bytes = self.buf.get(self.pos..self.pos + 4)?;
        let id = [id_bytes[0], id_bytes[1], id_bytes[2], id_bytes[3]];
        let size = read_u32_le(self.buf, self.pos + 4)? as usize;
        let data_start = self.pos + 8;
        let data = self.buf.get(data_start..data_start + size)?;
        // Chunks are word-aligned: an odd-sized payload is followed by a pad byte.
        let advance = 8 + size + (size & 1);
        self.pos += advance;
        Some(Chunk { id, data })
    }
}

/// Parse the outer RIFF wrapper, returning its form type (e.g. `b"AVI "`) and
/// the body of nested chunks. Returns `None` if the magic is not `RIFF`.
pub fn parse_riff(bytes: &[u8]) -> Option<([u8; 4], &[u8])> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" {
        return None;
    }
    let declared = read_u32_le(bytes, 4)? as usize;
    let form = [bytes[8], bytes[9], bytes[10], bytes[11]];
    // The declared size covers the form type + body; clamp to the real buffer
    // so a too-large size field can't read past the end. saturating_add avoids
    // wraparound when the declared size is near usize::MAX.
    let body_end = declared.saturating_add(8).min(bytes.len());
    let body = bytes.get(12..body_end)?;
    Some((form, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0); // word-alignment pad
        }
    }

    #[test]
    fn iterates_chunks_and_skips_pad() {
        let mut body = Vec::new();
        push_chunk(&mut body, b"00dc", &[1, 2, 3]); // odd -> padded
        push_chunk(&mut body, b"01wb", &[4, 5, 6, 7]);
        let chunks: Vec<_> = ChunkIter::new(&body).collect();
        assert_eq!(chunks.len(), 2);
        assert_eq!(&chunks[0].id, b"00dc");
        assert_eq!(chunks[0].data, &[1, 2, 3]);
        assert_eq!(&chunks[1].id, b"01wb");
        assert_eq!(chunks[1].data, &[4, 5, 6, 7]);
    }

    #[test]
    fn parses_nested_list() {
        let mut inner = Vec::new();
        push_chunk(&mut inner, b"strh", &[9; 8]);
        let mut list_payload = Vec::new();
        list_payload.extend_from_slice(b"strl");
        list_payload.extend_from_slice(&inner);
        let mut body = Vec::new();
        push_chunk(&mut body, b"LIST", &list_payload);

        let chunk = ChunkIter::new(&body).next().unwrap();
        assert!(chunk.is_list());
        let (form, nested) = chunk.list_contents().unwrap();
        assert_eq!(&form, b"strl");
        let inner_chunks: Vec<_> = ChunkIter::new(nested).collect();
        assert_eq!(&inner_chunks[0].id, b"strh");
        assert_eq!(inner_chunks[0].data.len(), 8);
    }

    #[test]
    fn truncated_chunk_stops_cleanly() {
        // A chunk header that claims more bytes than exist -> iterator ends.
        let mut body = Vec::new();
        body.extend_from_slice(b"00dc");
        body.extend_from_slice(&100u32.to_le_bytes()); // claims 100 bytes
        body.extend_from_slice(&[1, 2]); // but only 2 present
        assert_eq!(ChunkIter::new(&body).count(), 0);
    }

    #[test]
    fn parse_riff_rejects_bad_magic() {
        assert!(parse_riff(b"XXXX....AVI ").is_none());
        assert!(parse_riff(&[]).is_none());
    }
}
