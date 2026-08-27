//! What a playback failure says, in a form that survives the ABI.
//!
//! [`crate::decode::VideoError`] is the decoder's vocabulary: it says what went
//! wrong while decoding, in the terms the decoder had. A game reading an event
//! needs less detail and more stability -- a category it can branch on, a code
//! that does not move between releases, and an honest answer to "is trying
//! again worth anything?". [`PlaybackError`] is that view, and it is what the
//! event queue and the managed bridge carry.

use std::fmt;

use crate::decode::registry::BackendId;
use crate::decode::VideoError;

/// A stable classification of why playback failed.
///
/// The discriminants are part of the v1 contract: [`VideoErrorCategory::code`]
/// is what crosses the ABI, and a value never changes meaning. `#[non_exhaustive]`
/// because later categories are additions -- a seek that cannot be satisfied and
/// a GPU that refuses a frame are both coming, and neither has a producer yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoErrorCategory {
    /// The clip could not be loaded: the path did not resolve, the catalog had
    /// no such asset, or reading it failed.
    Source,
    /// Nothing compiled into this build decodes that container or codec on
    /// this device.
    Unsupported,
    /// A decoder rejected the bitstream.
    Decode,
    /// The source opened and carried no frames.
    Empty,
}

impl VideoErrorCategory {
    /// The value that crosses the ABI. Stable for the life of the contract.
    ///
    /// Zero is deliberately unused so a zeroed struct cannot read as a real
    /// category.
    pub fn code(self) -> u8 {
        match self {
            Self::Source => 1,
            Self::Unsupported => 2,
            Self::Decode => 3,
            Self::Empty => 4,
        }
    }

    /// The name used in logs and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Unsupported => "unsupported",
            Self::Decode => "decode",
            Self::Empty => "empty",
        }
    }

    /// Whether asking again could plausibly succeed without anything else
    /// changing.
    ///
    /// Only a missing source qualifies: a file being written, an asset still
    /// importing, a catalog that has not finished loading. A container nothing
    /// decodes, a bitstream a decoder rejected, and a clip with no frames all
    /// fail again identically, and retrying them is a busy loop that reports
    /// nothing new.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Source)
    }
}

impl fmt::Display for VideoErrorCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why one surface stopped playing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackError {
    category: VideoErrorCategory,
    message: String,
    /// Which backend produced it, when a backend did. A load failure has no
    /// backend: nothing was ever opened.
    backend: Option<BackendId>,
}

impl PlaybackError {
    /// The clip could not be loaded.
    pub fn source(message: impl Into<String>) -> Self {
        Self {
            category: VideoErrorCategory::Source,
            message: message.into(),
            backend: None,
        }
    }

    /// A decoder failed. `backend` is the one that was chosen, when the
    /// failure happened late enough for a choice to have been made.
    pub fn decode(error: &VideoError, backend: Option<BackendId>) -> Self {
        Self {
            category: error.category(),
            message: error.to_string(),
            backend,
        }
    }

    pub fn category(&self) -> VideoErrorCategory {
        self.category
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn backend(&self) -> Option<BackendId> {
        self.backend
    }

    pub fn is_retryable(&self) -> bool {
        self.category.is_retryable()
    }
}

impl fmt::Display for PlaybackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.backend {
            Some(backend) => write!(f, "{} [{}]", self.message, backend.as_str()),
            None => f.write_str(&self.message),
        }
    }
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
