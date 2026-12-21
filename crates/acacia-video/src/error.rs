//! What a playback failure says, in a form that survives the ABI.
//!
//! [`crate::decode::VideoError`] is the decoder's vocabulary: it says what went
//! wrong while decoding, in the terms the decoder had. A game reading an event
//! needs less detail and more stability -- a category it can branch on, a code
//! that does not move between releases, and an honest answer to "is trying
//! again worth anything?". [`VideoPlaybackError`] is that view, and it is what the
//! event queue and the managed bridge carry.

use std::fmt;

use crate::decode::VideoError;
use crate::decode::registry::BackendId;

/// A stable classification of why playback failed.
///
/// The discriminants are part of the media contract: [`VideoErrorCategory::code`]
/// is what crosses the ABI, and a value never changes meaning. `#[non_exhaustive]`
/// because later categories are additions -- a seek that cannot be satisfied is
/// still coming, and has no producer yet.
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
    /// A frame decoded and could not be put on the GPU, so the surface shows
    /// nothing while the playback behind it is healthy.
    Presentation,
    /// The engine is already decoding as much video as it will, so this surface
    /// was not given a decoder. Nothing is wrong with the media or the device.
    Capacity,
}

impl VideoErrorCategory {
    /// The value that crosses the ABI. Stable for the life of the contract.
    ///
    /// Zero is deliberately unused so a zeroed struct cannot read as a real
    /// category.
    pub(crate) fn code_internal(self) -> u8 {
        match self {
            Self::Source => 1,
            Self::Unsupported => 2,
            Self::Decode => 3,
            Self::Empty => 4,
            Self::Presentation => 5,
            Self::Capacity => 6,
        }
    }

    /// The name used in logs and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Unsupported => "unsupported",
            Self::Decode => "decode",
            Self::Empty => "empty",
            Self::Presentation => "presentation",
            Self::Capacity => "capacity",
        }
    }

    /// Whether asking again could plausibly succeed without anything else
    /// changing.
    ///
    /// Two qualify, for different reasons and with different askers. A missing
    /// source is a file still being written, an asset still importing, or a
    /// catalog that has not finished loading, and the caller is what asks
    /// again. A presentation failure is a device that refused memory or a
    /// submission, and the next frame's upload asks again on its own -- so the
    /// flag says the picture may come back, rather than inviting a game to
    /// reload a clip that decoded perfectly well.
    ///
    /// A container nothing decodes, a bitstream a decoder rejected, and a clip
    /// with no frames all fail again identically, and retrying them is a busy
    /// loop that reports nothing new.
    ///
    /// Capacity is the third, and it is the caller that asks again: the room is
    /// freed by another surface stopping, which is a thing a game does rather
    /// than a thing that happens.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Source | Self::Presentation | Self::Capacity)
    }
}

impl fmt::Display for VideoErrorCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why one surface stopped playing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoPlaybackError {
    category: VideoErrorCategory,
    message: String,
    /// Which backend produced it, when a backend did. A load failure has no
    /// backend: nothing was ever opened.
    backend: Option<BackendId>,
}

impl VideoPlaybackError {
    /// The clip could not be loaded.
    pub fn source(message: impl Into<String>) -> Self {
        Self {
            category: VideoErrorCategory::Source,
            message: message.into(),
            backend: None,
        }
    }

    /// A frame decoded and could not be presented.
    ///
    /// No backend, and not for want of knowing which one: the decoder that
    /// produced the frame did its job, so naming it would point a reader at the
    /// half that worked.
    pub fn presentation(message: impl Into<String>) -> Self {
        Self {
            category: VideoErrorCategory::Presentation,
            message: message.into(),
            backend: None,
        }
    }

    /// A decoder failed. `backend` is the one that was chosen, when the
    /// failure happened late enough for a choice to have been made.
    pub(crate) fn decode_internal(error: &VideoError, backend: Option<BackendId>) -> Self {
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

    pub(crate) fn backend_internal(&self) -> Option<BackendId> {
        self.backend
    }

    pub fn is_retryable(&self) -> bool {
        self.category.is_retryable()
    }
}

impl fmt::Display for VideoPlaybackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.backend {
            Some(backend) => write!(f, "{} [{}]", self.message, backend.as_str()),
            None => f.write_str(&self.message),
        }
    }
}

/// Failure handing a decoded video frame to the GPU presenter.
#[derive(Debug, thiserror::Error)]
pub enum VideoPresentationError {
    #[cfg(feature = "ui")]
    #[error("the GPU refused a video frame: {0}")]
    UploadRefused(#[from] acacia_ui_paint::UIDynamicSourceError),
    #[error("the GPU refused a video frame")]
    FrameRefused,
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
