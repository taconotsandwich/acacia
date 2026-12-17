//! Stable generational identity for native lifecycle events.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotId {
    pub index: u32,
    pub generation: u32,
}

impl SlotId {
    /// Invalid generational identity.
    pub const INVALID: Self = Self {
        index: u32::MAX,
        generation: u32::MAX,
    };
}

/// Opaque playback identity, unique across slot reuse, resets, and worlds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TweenId {
    #[doc(hidden)]
    pub session: u64,
    #[doc(hidden)]
    pub slot: SlotId,
}

impl TweenId {
    pub const INVALID: Self = Self {
        session: 0,
        slot: SlotId {
            index: 0,
            generation: 0,
        },
    };
    pub fn is_valid(self) -> bool {
        self.session != 0
    }
    #[doc(hidden)]
    pub fn new(session: u64, slot: SlotId) -> Self {
        if session == 0 || slot == SlotId::INVALID {
            Self::INVALID
        } else {
            Self { session, slot }
        }
    }
}
impl Default for TweenId {
    fn default() -> Self {
        Self::INVALID
    }
}
impl core::fmt::Display for TweenId {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            formatter,
            "{:016x}:{:08x}:{:08x}",
            self.session, self.slot.index, self.slot.generation
        )
    }
}
