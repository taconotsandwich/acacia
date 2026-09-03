use std::fmt;

use crate::capability::{DecoderCapability, FfmpegRequirements};

/// Expected importer outcome for one author-media source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthorMediaDisposition {
    /// FFmpeg can turn the source into the runtime profile.
    Transcode,
    /// The source is not video and must produce an actionable refusal.
    Reject,
}

impl fmt::Display for AuthorMediaDisposition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Transcode => "transcode",
            Self::Reject => "reject",
        })
    }
}

/// Media shape selected for one author-facing fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthorMediaKind {
    /// H.264 pictures and AAC sound in an ISO base-media container.
    H264AacMp4,
    /// VP9 pictures and Opus sound in WebM.
    Vp9OpusWebM,
    /// HEVC pictures without a soundtrack in MP4.
    HevcMp4,
    /// A multi-frame GIF animation.
    AnimatedGif,
    /// Opus audio in WebM with no video track.
    AudioOnlyWebM,
    /// AV1 Main-profile 10-bit 4:2:0 pictures in WebM.
    TenBitAv1WebM,
    /// VP9 and Opus WebM content stored under an MP4 suffix.
    WebMNamedMp4,
}

impl AuthorMediaKind {
    /// Container established by probing the bytes.
    pub(super) const fn container(self) -> &'static str {
        match self {
            Self::H264AacMp4 | Self::HevcMp4 => "MP4",
            Self::AnimatedGif => "GIF",
            Self::Vp9OpusWebM | Self::AudioOnlyWebM | Self::TenBitAv1WebM | Self::WebMNamedMp4 => {
                "WebM"
            }
        }
    }

    /// Video codec established by probing the bytes, when one exists.
    pub(super) const fn video_codec(self) -> Option<&'static str> {
        match self {
            Self::H264AacMp4 => Some("H.264"),
            Self::Vp9OpusWebM | Self::WebMNamedMp4 => Some("VP9"),
            Self::HevcMp4 => Some("HEVC"),
            Self::AnimatedGif => Some("GIF"),
            Self::AudioOnlyWebM => None,
            Self::TenBitAv1WebM => Some("AV1"),
        }
    }

    /// Audio codec established by probing the bytes, when one exists.
    pub(super) const fn audio_codec(self) -> Option<&'static str> {
        match self {
            Self::H264AacMp4 => Some("AAC"),
            Self::Vp9OpusWebM | Self::AudioOnlyWebM | Self::WebMNamedMp4 => Some("Opus"),
            Self::HevcMp4 | Self::AnimatedGif | Self::TenBitAv1WebM => None,
        }
    }
}

/// One small source an author can hand to the import pipeline.
#[derive(Clone, Debug)]
pub(super) struct AuthorMediaSpec {
    /// Path relative to the shared fixture directory.
    pub(super) file: &'static str,
    /// Plain-language reason this source belongs in the importer matrix.
    pub(super) purpose: &'static str,
    /// Codec and container recipe used to produce the bytes.
    pub(super) kind: AuthorMediaKind,
    /// Whether the importer must transcode or refuse this source.
    pub(super) disposition: AuthorMediaDisposition,
    /// Named engine-profile refusal, present only for a decodable noncanonical profile.
    pub(super) engine_refusal: Option<&'static str>,
    /// Host FFmpeg components needed to regenerate and inspect this source.
    pub(super) ffmpeg_requirements: FfmpegRequirements,
}

/// Return the author media checked in beside, but kept out of, the runtime matrix.
pub(super) fn author_media_specs() -> Vec<AuthorMediaSpec> {
    vec![
        AuthorMediaSpec {
            file: "author/h264_aac.mp4",
            purpose: "Represents the H.264 and AAC MP4 most commonly dragged into an editor.",
            kind: AuthorMediaKind::H264AacMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::H264],
                &["libx264", "aac"],
                &["mp4"],
            ),
        },
        AuthorMediaSpec {
            file: "author/vp9_opus.webm",
            purpose: "Proves WebM is inspected for VP9 rather than assumed to contain AV1.",
            kind: AuthorMediaKind::Vp9OpusWebM,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Vp9],
                &["libvpx-vp9", "libopus"],
                &["webm"],
            ),
        },
        AuthorMediaSpec {
            file: "author/hevc.mp4",
            purpose: "Exercises HEVC author media while recording when libx265 is unavailable.",
            kind: AuthorMediaKind::HevcMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Hevc],
                &["libx265"],
                &["mp4"],
            ),
        },
        AuthorMediaSpec {
            file: "author/animated.gif",
            purpose: "Carries multiple GIF frames so animation is not mistaken for one still image.",
            kind: AuthorMediaKind::AnimatedGif,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Gif],
                &["gif"],
                &["gif"],
            ),
        },
        AuthorMediaSpec {
            file: "author/audio_only.webm",
            purpose: "Carries Opus in a WebM container but deliberately has no video track.",
            kind: AuthorMediaKind::AudioOnlyWebM,
            disposition: AuthorMediaDisposition::Reject,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(&[], &["libopus"], &["webm"]),
        },
        AuthorMediaSpec {
            file: "author/ten_bit_av1.webm",
            purpose: "Carries AV1 Main-profile 10-bit 4:2:0 author video for import-time conversion.",
            kind: AuthorMediaKind::TenBitAv1WebM,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: Some(
                "AV1 Main profile at 10-bit 4:2:0 is refused because every engine backend publishes only 8-bit 4:2:0 planes; preserving it would defer a guaranteed failure to runtime",
            ),
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Av1],
                &["libsvtav1"],
                &["webm"],
            ),
        },
        AuthorMediaSpec {
            file: "author/webm_content.mp4",
            purpose: "Stores VP9 and Opus WebM bytes under an MP4 suffix so content must outrank the name.",
            kind: AuthorMediaKind::WebMNamedMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Vp9],
                &["libvpx-vp9", "libopus"],
                &["webm"],
            ),
        },
    ]
}
