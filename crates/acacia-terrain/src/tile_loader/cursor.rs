// ---------------------------------------------------------------------------
// Cursor helper
// ---------------------------------------------------------------------------

/// Internal byte-cursor used by the chunk decoders. Public so chunk
/// helpers from this module can be reused by callers (notably the
/// per-chunk insta snapshots in the tests below).
pub struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    pub fn is_empty(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn read_bytes(&mut self, n: usize) -> Result<Vec<u8>, TileBlobError> {
        if self.remaining() < n {
            return Err(TileBlobError::UnexpectedEof {
                needed: n,
                remaining: self.remaining(),
            });
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice.to_vec())
    }

    fn read_u8(&mut self) -> Result<u8, TileBlobError> {
        if self.remaining() < 1 {
            return Err(TileBlobError::UnexpectedEof {
                needed: 1,
                remaining: self.remaining(),
            });
        }
        let v = self.bytes[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_u32(&mut self) -> Result<u32, TileBlobError> {
        if self.remaining() < 4 {
            return Err(TileBlobError::UnexpectedEof {
                needed: 4,
                remaining: self.remaining(),
            });
        }
        let mut buf = [0u8; 4];
        buf.copy_from_slice(&self.bytes[self.pos..self.pos + 4]);
        self.pos += 4;
        Ok(u32::from_le_bytes(buf))
    }

    fn expect_magic(&mut self, expected: &'static [u8]) -> Result<(), TileBlobError> {
        if self.remaining() < expected.len() {
            return Err(TileBlobError::UnexpectedEof {
                needed: expected.len(),
                remaining: self.remaining(),
            });
        }
        let actual = &self.bytes[self.pos..self.pos + expected.len()];
        if actual != expected {
            return Err(TileBlobError::BadMagic {
                expected,
                actual: actual.to_vec(),
            });
        }
        self.pos += expected.len();
        Ok(())
    }

}

