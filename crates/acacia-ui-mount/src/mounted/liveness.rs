//! Arena-indexed liveness bitset with summary words.
//!
//! One bit per node slot answers membership in O(1), and one summary bit per
//! 64-slot word skips runs of parked slots during ordered live-node traversal
//! without touching parked payloads or allocating per pass.

/// Arena-indexed liveness bitset owned by a [`super::MountedUIInstance`].
#[derive(Clone, Debug, Default)]
pub(crate) struct LiveBitset {
    words: Vec<u64>,
    summary: Vec<u64>,
    len: usize,
}

/// Borrowed `Copy` view of a [`LiveBitset`] carried by [`super::MountedDom`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveBits<'a> {
    words: &'a [u64],
    summary: &'a [u64],
    len: usize,
}

impl LiveBitset {
    /// A bitset of `len` slots, every slot initially live.
    pub(crate) fn all_live(len: usize) -> Self {
        let mut bitset = Self::default();
        bitset.extend_live(len);
        bitset
    }

    /// Borrow a read-only `Copy` view of this bitset.
    pub(crate) fn view(&self) -> LiveBits<'_> {
        LiveBits {
            words: &self.words,
            summary: &self.summary,
            len: self.len,
        }
    }

    /// Append one live slot to the end of the bitset.
    pub(crate) fn push_live(&mut self) {
        self.extend_live(1);
    }

    /// Append `count` live slots to the end of the bitset.
    pub(crate) fn extend_live(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let start = self.len;
        let new_len = start + count;
        let needed_words = new_len.div_ceil(64);
        if needed_words > self.words.len() {
            self.words.resize(needed_words, 0);
        }
        let needed_summary = needed_words.div_ceil(64);
        if needed_summary > self.summary.len() {
            self.summary.resize(needed_summary, 0);
        }
        self.len = new_len;
        self.set_range(start as u32, count as u32, true);
    }

    /// Mark slot `index` live (`true`) or parked (`false`).
    pub(crate) fn set(&mut self, index: u32, live: bool) {
        let idx = index as usize;
        debug_assert!(idx < self.len, "liveness index {idx} out of bounds (len {})", self.len);
        let word_idx = idx >> 6;
        let bit = 1u64 << (idx & 63);
        if live {
            self.words[word_idx] |= bit;
            self.summary[word_idx >> 6] |= 1u64 << (word_idx & 63);
        } else {
            self.words[word_idx] &= !bit;
            if self.words[word_idx] == 0 {
                self.summary[word_idx >> 6] &= !(1u64 << (word_idx & 63));
            }
        }
    }

    /// Mark `[start .. start + length)` live (`true`) or parked (`false`).
    pub(crate) fn set_range(&mut self, start: u32, length: u32, live: bool) {
        if length == 0 {
            return;
        }
        let first = start as usize;
        let end = first + length as usize;
        debug_assert!(
            end <= self.len,
            "liveness range {first}..{end} out of bounds (len {})",
            self.len
        );

        let first_word = first >> 6;
        let last_word = (end - 1) >> 6;
        if first_word == last_word {
            let count = end - first;
            let mask = if count == 64 { !0u64 } else { (1u64 << count) - 1 } << (first & 63);
            self.apply_word_mask(first_word, mask, live);
            return;
        }

        let head_mask = !0u64 << (first & 63);
        self.apply_word_mask(first_word, head_mask, live);

        for word_idx in (first_word + 1)..last_word {
            self.apply_word_mask(word_idx, !0u64, live);
        }

        let tail_bits = ((end - 1) & 63) + 1;
        let tail_mask = if tail_bits == 64 {
            !0u64
        } else {
            (1u64 << tail_bits) - 1
        };
        self.apply_word_mask(last_word, tail_mask, live);
    }

    fn apply_word_mask(&mut self, word_idx: usize, mask: u64, live: bool) {
        if live {
            self.words[word_idx] |= mask;
            self.summary[word_idx >> 6] |= 1u64 << (word_idx & 63);
        } else {
            self.words[word_idx] &= !mask;
            if self.words[word_idx] == 0 {
                self.summary[word_idx >> 6] &= !(1u64 << (word_idx & 63));
            }
        }
    }

    /// Whether `index` is live.
    #[inline]
    pub(crate) fn is_live(&self, index: u32) -> bool {
        self.view().is_live(index)
    }

    /// Next live index `>= from`, or `None` when none remain.
    #[inline]
    pub(crate) fn next_live_index(&self, from: u32) -> Option<u32> {
        self.view().next_live_index(from)
    }
}

impl LiveBits<'_> {
    /// Whether `index` is live.
    #[inline]
    pub(crate) fn is_live(self, index: u32) -> bool {
        let idx = index as usize;
        idx < self.len && ((self.words[idx >> 6] >> (idx & 63)) & 1) != 0
    }

    /// Next live index `>= from`, skipping empty words through the summary layer.
    #[inline]
    pub(crate) fn next_live_index(self, from: u32) -> Option<u32> {
        let start = from as usize;
        if start >= self.len {
            return None;
        }
        let mut word_idx = start >> 6;
        let first = self.words[word_idx] & (!0u64 << (start & 63));
        if first != 0 {
            let idx = (word_idx << 6) + first.trailing_zeros() as usize;
            return (idx < self.len).then_some(idx as u32);
        }
        word_idx += 1;
        if word_idx >= self.words.len() {
            return None;
        }
        let mut sum_idx = word_idx >> 6;
        let first_sum = self.summary[sum_idx] & (!0u64 << (word_idx & 63));
        let next_word = if first_sum != 0 {
            (sum_idx << 6) + first_sum.trailing_zeros() as usize
        } else {
            sum_idx += 1;
            while sum_idx < self.summary.len() && self.summary[sum_idx] == 0 {
                sum_idx += 1;
            }
            if sum_idx >= self.summary.len() {
                return None;
            }
            (sum_idx << 6) + self.summary[sum_idx].trailing_zeros() as usize
        };
        if next_word >= self.words.len() {
            return None;
        }
        let word = self.words[next_word];
        debug_assert!(word != 0, "summary bit set for empty liveness word {next_word}");
        let idx = (next_word << 6) + word.trailing_zeros() as usize;
        (idx < self.len).then_some(idx as u32)
    }
}
