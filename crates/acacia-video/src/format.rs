//! What a clip is encoded as, in the engine's own vocabulary.
//!
//! Metadata used to carry whatever string FFmpeg happened to print, so asking
//! "can this be played?" meant matching text a backend chose. These enums are
//! the engine's answer instead, and each backend maps its own names into them.
//! `Other` keeps a name the engine does not model rather than losing it, which
//! is what lets the importer report a useful rejection. The audio codec inside a
//! container is here for the same reason the video one is.

use std::fmt;

/// The video codec inside a container.
///
/// `#[non_exhaustive]`: a codec the engine learns to decode is an addition, not
/// a breaking change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoCodec {
    /// The canonical profile's video codec, and the only one the runtime plays.
    Av1,
    H264,
    Hevc,
    Vp8,
    Vp9,
    Gif,
    Mjpeg,
    /// A codec a backend named that the engine does not model. Import decides
    /// whether to transcode or reject it; the runtime never plays it.
    Other(String),
}

impl VideoCodec {
    /// Map a backend's own codec name onto the engine's vocabulary.
    pub fn from_backend_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "av1" | "av01" | "libaom-av1" | "libdav1d" => Self::Av1,
            "h264" | "avc" | "avc1" | "libx264" => Self::H264,
            "hevc" | "h265" | "hvc1" | "libx265" => Self::Hevc,
            "vp8" | "libvpx" => Self::Vp8,
            "vp9" | "vp09" | "libvpx-vp9" => Self::Vp9,
            "gif" => Self::Gif,
            "mjpeg" => Self::Mjpeg,
            _ => Self::Other(name.to_owned()),
        }
    }

    /// Whether the engine's runtime backends decode this codec.
    ///
    /// The canonical profile is deliberately one codec wide: anything else is
    /// the importer's problem, transcoded before it ever reaches a player.
    pub fn is_playable(&self) -> bool {
        matches!(self, Self::Av1)
    }

    /// The name to show a person, and what `Other` round-trips.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Av1 => "av1",
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Vp8 => "vp8",
            Self::Vp9 => "vp9",
            Self::Gif => "gif",
            Self::Mjpeg => "mjpeg",
            Self::Other(name) => name,
        }
    }
}

impl fmt::Display for VideoCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The container holding a clip's streams.
///
/// `#[non_exhaustive]` for the same reason as [`VideoCodec`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoContainer {
    /// The canonical profile's container.
    WebM,
    /// Matroska, where a backend named it specifically. A demuxer that accepts
    /// the whole family cannot tell the two apart -- see `from_backend_name`.
    Matroska,
    Mp4,
    Ogg,
    Avi,
    Gif,
    /// A container a backend named that the engine does not model.
    Other(String),
}

impl VideoContainer {
    /// Map a backend's own container name onto the engine's vocabulary.
    ///
    /// A demuxer that handles a whole family reports every name it accepts,
    /// joined by commas: FFmpeg calls the one covering WebM `matroska,webm`,
    /// and opens both kinds of file with it. The demuxer name alone therefore
    /// cannot say which of the two a file is, and this reports the canonical
    /// profile's container, WebM, whenever the family is offered. Telling a
    /// strict Matroska file apart needs more than the name.
    pub fn from_backend_name(name: &str) -> Self {
        let lowered = name.trim().to_ascii_lowercase();
        let mut accepted = lowered.split(',').map(str::trim);
        if lowered.split(',').any(|part| part.trim() == "webm") {
            return Self::WebM;
        }
        match accepted.next().unwrap_or("") {
            "matroska" | "mkv" => Self::Matroska,
            "mp4" | "mov" | "m4v" => Self::Mp4,
            "ogg" | "ogv" => Self::Ogg,
            "avi" => Self::Avi,
            "gif" => Self::Gif,
            _ => Self::Other(name.trim().to_owned()),
        }
    }

    /// The name to show a person, and what `Other` round-trips.
    pub fn as_str(&self) -> &str {
        match self {
            Self::WebM => "webm",
            Self::Matroska => "matroska",
            Self::Mp4 => "mp4",
            Self::Ogg => "ogg",
            Self::Avi => "avi",
            Self::Gif => "gif",
            Self::Other(name) => name,
        }
    }
}

impl fmt::Display for VideoContainer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The audio codec of a stream inside a video container.
///
/// Separate from `acacia_audio::AudioCodec`, which names the two formats the
/// audio importer loads standalone clips from. This is the vocabulary of what
/// turns up alongside video, and the crate models it without depending on the
/// optional `audio` feature.
///
/// `#[non_exhaustive]` for the same reason as [`VideoCodec`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoAudioCodec {
    /// The canonical profile's audio codec, and the only one the runtime plays.
    Opus,
    Aac,
    Vorbis,
    Mp3,
    Flac,
    /// A codec a backend named that the engine does not model.
    ///
    /// This is where the PCM family lands. `pcm_s16le` and `pcm_f32be` are
    /// different formats rather than aliases, so collapsing them to one
    /// `Pcm` variant would discard the half of the name that says how to read
    /// the samples. Import transcodes them and needs the full name to say
    /// which one it found.
    Other(String),
}

impl VideoAudioCodec {
    /// Map a backend's own codec name onto the engine's vocabulary.
    pub fn from_backend_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "opus" | "libopus" => Self::Opus,
            // Aliases of one codec, unlike the PCM names above.
            "aac" | "aac_latm" | "mp4a" | "libfdk_aac" => Self::Aac,
            "vorbis" | "libvorbis" => Self::Vorbis,
            "mp3" | "mp3float" | "libmp3lame" => Self::Mp3,
            "flac" => Self::Flac,
            _ => Self::Other(name.to_owned()),
        }
    }

    /// Whether the engine's runtime backends decode this codec.
    pub fn is_playable(&self) -> bool {
        matches!(self, Self::Opus)
    }

    /// The name to show a person, and what `Other` round-trips.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Opus => "opus",
            Self::Aac => "aac",
            Self::Vorbis => "vorbis",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Other(name) => name,
        }
    }
}

impl fmt::Display for VideoAudioCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "tests/format/mod.rs"]
mod tests;
