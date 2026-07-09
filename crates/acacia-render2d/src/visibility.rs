//! Per-frame visibility bitset for 2D entities. Populated by the frustum
//! culling system in the `2d/sprite` branch; foundation only defines the
//! resource type so other crates can declare dependencies on it.

use acacia_core::Resource;

#[derive(Debug, Default, Clone)]
pub struct VisibilityBitset2D {
    /// One bit per entity index. `bits[i / 64] >> (i % 64) & 1` is set when
    /// entity `i` is visible this frame.
    pub bits: Vec<u64>,
}

impl VisibilityBitset2D {
    pub fn new() -> Self {
        Self { bits: Vec::new() }
    }

    /// Clear all bits without reallocating.
    pub fn clear(&mut self) {
        for word in &mut self.bits {
            *word = 0;
        }
    }

    /// Test whether entity index `i` is visible.
    pub fn test(&self, i: usize) -> bool {
        let word = i / 64;
        let bit = i % 64;
        self.bits
            .get(word)
            .map(|w| (w >> bit) & 1 != 0)
            .unwrap_or(false)
    }

    /// Set entity index `i` to visible.
    pub fn set(&mut self, i: usize) {
        let word = i / 64;
        let bit = i % 64;
        if word >= self.bits.len() {
            self.bits.resize(word + 1, 0);
        }
        self.bits[word] |= 1u64 << bit;
    }
}

impl Resource for VisibilityBitset2D {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_test() {
        let mut b = VisibilityBitset2D::new();
        assert!(!b.test(0));
        b.set(0);
        b.set(65);
        b.set(127);
        assert!(b.test(0));
        assert!(!b.test(1));
        assert!(b.test(65));
        assert!(b.test(127));
        assert!(!b.test(128));
    }

    #[test]
    fn clear_keeps_capacity() {
        let mut b = VisibilityBitset2D::new();
        b.set(100);
        let before = b.bits.len();
        b.clear();
        assert_eq!(b.bits.len(), before);
        assert!(!b.test(100));
    }
}
