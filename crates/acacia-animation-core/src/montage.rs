use serde::{Deserialize, Serialize};

/// Named section identifier within a montage asset.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MontageSection {
    pub name: String,
}

impl MontageSection {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

/// What a new montage does to the playback already holding its slot. Every play
/// names one, or takes the one authored on the montage: replacing a playback is
/// never an accident.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SlotReplacement {
    /// Keep the current playback; the new one ends as `Rejected`.
    Reject = 0,
    /// Interrupt the current playback and let it fade out under the new one.
    BlendOut = 1,
    /// Interrupt the current playback and drop its pose at once.
    Cut = 2,
}

impl SlotReplacement {
    pub(crate) const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Reject),
            1 => Some(Self::BlendOut),
            2 => Some(Self::Cut),
            _ => None,
        }
    }
}

/// What a playback that named a section it does not have, or that holds no
/// authority any more, gets back from a section request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum MontageSectionError {
    #[error("the playback is not the active montage of any slot")]
    NotActive,
    #[error("the montage has no such section")]
    UnknownSection,
}
