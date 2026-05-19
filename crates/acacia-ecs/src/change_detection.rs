use std::sync::atomic::{AtomicU64, Ordering};

/// A thread-safe, growable bit vector backed by atomic 64-bit words.
///
/// Used for per-column dirty flags in change detection. Each bit corresponds
/// to a row index in an archetype column.
pub struct AtomicBitVec {
    words: Vec<AtomicU64>,
    len: usize,
}

impl Clone for AtomicBitVec {
    fn clone(&self) -> Self {
        let words = self
            .words
            .iter()
            .map(|w| AtomicU64::new(w.load(Ordering::Relaxed)))
            .collect();
        Self {
            words,
            len: self.len,
        }
    }
}

impl AtomicBitVec {
    pub fn new(len: usize) -> Self {
        let word_count = len.div_ceil(64);
        let words = (0..word_count).map(|_| AtomicU64::new(0)).collect();
        Self { words, len }
    }

    /// Set bit at `index`.
    pub fn set(&self, index: usize) {
        assert!(index < self.len, "index out of bounds");
        let word = index / 64;
        let bit = index % 64;
        self.words[word].fetch_or(1 << bit, Ordering::Relaxed);
    }

    /// Test bit at `index`.
    pub fn test(&self, index: usize) -> bool {
        assert!(index < self.len, "index out of bounds");
        let word = index / 64;
        let bit = index % 64;
        self.words[word].load(Ordering::Relaxed) & (1 << bit) != 0
    }

    /// Clear all bits.
    pub fn clear_all(&self) {
        for w in &self.words {
            w.store(0, Ordering::Relaxed);
        }
    }

    /// Test if any bit is set.
    pub fn any_set(&self) -> bool {
        self.words.iter().any(|w| w.load(Ordering::Relaxed) != 0)
    }

    /// Grow to accommodate `new_len` bits. New bits are cleared.
    pub fn grow(&mut self, new_len: usize) {
        if new_len <= self.len {
            return;
        }
        let old_word_count = self.words.len();
        let new_word_count = new_len.div_ceil(64);
        for _ in old_word_count..new_word_count {
            self.words.push(AtomicU64::new(0));
        }
        self.len = new_len;
    }

    /// Mirror of BlobVec::swap_remove for bit tracking.
    ///
    /// Copies the bit at `last` to `index`, then clears `last`.
    pub fn swap_remove(&mut self, index: usize, last: usize) {
        assert!(index < self.len, "index out of bounds");
        assert!(last < self.len, "last out of bounds");
        if index == last {
            let word = index / 64;
            let bit = index % 64;
            self.words[word].fetch_and(!(1 << bit), Ordering::Relaxed);
            return;
        }
        let last_set = self.test(last);
        let word_idx = index / 64;
        let bit_idx = index % 64;
        if last_set {
            self.words[word_idx].fetch_or(1 << bit_idx, Ordering::Relaxed);
        } else {
            self.words[word_idx].fetch_and(!(1 << bit_idx), Ordering::Relaxed);
        }
        let word_last = last / 64;
        let bit_last = last % 64;
        self.words[word_last].fetch_and(!(1 << bit_last), Ordering::Relaxed);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// A consumer ID for change detection tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConsumerId(pub u32);

/// Manages change detection consumer registration.
pub struct ChangeDetection {
    consumers: Vec<&'static str>,
}

impl ChangeDetection {
    pub fn new() -> Self {
        Self {
            consumers: Vec::new(),
        }
    }

    pub fn register_consumer(&mut self, name: &'static str) -> ConsumerId {
        let id = ConsumerId(self.consumers.len() as u32);
        self.consumers.push(name);
        id
    }

    pub fn consumer_count(&self) -> u32 {
        self.consumers.len() as u32
    }
}

impl Default for ChangeDetection {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_test_single_bit() {
        let bv = AtomicBitVec::new(64);
        bv.set(0);
        assert!(bv.test(0));
        assert!(!bv.test(1));
        assert!(!bv.test(63));
    }

    #[test]
    fn clear_all_works() {
        let bv = AtomicBitVec::new(64);
        bv.set(0);
        bv.set(31);
        bv.set(63);
        assert!(bv.any_set());
        bv.clear_all();
        assert!(!bv.any_set());
        assert!(!bv.test(0));
        assert!(!bv.test(31));
        assert!(!bv.test(63));
    }

    #[test]
    fn any_set_detects_set_bits() {
        let bv = AtomicBitVec::new(128);
        assert!(!bv.any_set());
        bv.set(65);
        assert!(bv.any_set());
        bv.clear_all();
        assert!(!bv.any_set());
    }

    #[test]
    fn grow_adds_capacity() {
        let mut bv = AtomicBitVec::new(64);
        assert_eq!(bv.len(), 64);
        bv.grow(128);
        assert_eq!(bv.len(), 128);
        bv.set(127);
        assert!(bv.test(127));
    }

    #[test]
    fn grow_noop_when_smaller() {
        let mut bv = AtomicBitVec::new(128);
        bv.set(100);
        bv.grow(64);
        assert_eq!(bv.len(), 128);
        assert!(bv.test(100));
    }

    #[test]
    fn swap_remove_moves_bit_from_last_to_index() {
        let mut bv = AtomicBitVec::new(64);
        bv.set(63);
        assert!(!bv.test(5));
        assert!(bv.test(63));

        bv.swap_remove(5, 63);

        assert!(bv.test(5));
        assert!(!bv.test(63));
    }

    #[test]
    fn swap_remove_same_index_clears_bit() {
        let mut bv = AtomicBitVec::new(64);
        bv.set(10);
        assert!(bv.test(10));

        bv.swap_remove(10, 10);

        assert!(!bv.test(10));
    }

    #[test]
    fn swap_remove_unset_last_clears_index() {
        let mut bv = AtomicBitVec::new(64);
        bv.set(5);
        assert!(bv.test(5));
        assert!(!bv.test(63));

        bv.swap_remove(5, 63);

        assert!(!bv.test(5));
        assert!(!bv.test(63));
    }

    #[test]
    fn multiple_bits_across_words() {
        let bv = AtomicBitVec::new(200);
        let indices = [0usize, 1, 63, 64, 65, 127, 128, 129, 199];
        for &i in &indices {
            bv.set(i);
        }
        for &i in &indices {
            assert!(bv.test(i), "expected bit {i} to be set");
        }
        assert!(!bv.test(2));
        assert!(!bv.test(62));
        assert!(!bv.test(66));
        assert!(!bv.test(126));
        assert!(!bv.test(130));
        assert!(!bv.test(198));
    }

    #[test]
    fn register_consumer_returns_sequential_ids() {
        let mut cd = ChangeDetection::new();
        let id0 = cd.register_consumer("system_a");
        let id1 = cd.register_consumer("system_b");
        let id2 = cd.register_consumer("system_c");
        assert_eq!(id0, ConsumerId(0));
        assert_eq!(id1, ConsumerId(1));
        assert_eq!(id2, ConsumerId(2));
    }

    #[test]
    fn consumer_count_tracks_count() {
        let mut cd = ChangeDetection::new();
        assert_eq!(cd.consumer_count(), 0);
        cd.register_consumer("a");
        assert_eq!(cd.consumer_count(), 1);
        cd.register_consumer("b");
        assert_eq!(cd.consumer_count(), 2);
        cd.register_consumer("c");
        assert_eq!(cd.consumer_count(), 3);
    }
}
