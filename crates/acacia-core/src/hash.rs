//! Deterministic non-cryptographic hashing primitives.

/// Streaming 64-bit FNV-1a hasher (`0xcbf29ce484222325` / `0x100000001b3`).
///
/// Use [`fnv1a64`] for a single contiguous slice or feed disjoint fields
/// incrementally through [`Fnv1a64::update`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fnv1a64(u64);

impl Fnv1a64 {
    /// Standard 64-bit FNV-1a offset basis.
    pub const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    /// Standard 64-bit FNV-1a prime.
    pub const PRIME: u64 = 0x0000_0100_0000_01b3;

    /// Construct a hasher initialized to [`Self::OFFSET_BASIS`].
    #[must_use]
    pub const fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }

    /// Mix a byte slice into the hash state.
    pub const fn update(&mut self, bytes: &[u8]) {
        let mut index = 0;
        while index < bytes.len() {
            self.0 ^= bytes[index] as u64;
            self.0 = self.0.wrapping_mul(Self::PRIME);
            index += 1;
        }
    }

    /// Mix a 32-bit unsigned integer in little-endian byte order.
    pub const fn update_u32_le(&mut self, value: u32) {
        self.update(&value.to_le_bytes());
    }

    /// Mix a 64-bit unsigned integer in little-endian byte order.
    pub const fn update_u64_le(&mut self, value: u64) {
        self.update(&value.to_le_bytes());
    }

    /// Return the accumulated 64-bit digest.
    #[must_use]
    pub const fn finish(self) -> u64 {
        self.0
    }
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute the 32-bit FNV-1a hash of `bytes` (`0x811c9dc5` / `0x01000193`).
#[must_use]
pub const fn fnv1a32(bytes: &[u8]) -> u32 {
    const OFFSET_BASIS: u32 = 0x811c_9dc5;
    const PRIME: u32 = 0x0100_0193;
    let mut hash = OFFSET_BASIS;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u32;
        hash = hash.wrapping_mul(PRIME);
        index += 1;
    }
    hash
}

/// Compute the 64-bit FNV-1a hash of `bytes`.
#[must_use]
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hasher = Fnv1a64::new();
    hasher.update(bytes);
    hasher.finish()
}

#[cfg(test)]
#[path = "tests/hash.rs"]
mod tests;
