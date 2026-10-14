//! Stable generational identity for native lifecycle events.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TweenId {
    pub index: u32,
    pub generation: u32,
}

impl TweenId {
    /// Invalid generational identity.
    pub const INVALID: Self = Self {
        index: u32::MAX,
        generation: u32::MAX,
    };

    /// `true` iff this id is not the [`INVALID`](Self::INVALID) sentinel.
    #[inline]
    pub fn is_valid(&self) -> bool {
        *self != Self::INVALID
    }
}
